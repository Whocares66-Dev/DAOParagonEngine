//! The explore camera's rules as plain data (issue #392): the zoom, pitch and orbit, the focus's ease, the pull-in, the tactical
//! view's pan, and the roofs' fade, with places as [`Vec3`] (x, y, z in the game's own space, z up) and no engine, clock or
//! window in them. The app crate (`paragon`, camera/) reads the input and the walked creature, calls these with the frame's
//! seconds and writes the answer to the camera's transform; what comes from PhysX (a capsule's sweep, a ray) comes in through
//! [`Sweeps`].
//!
//! The reading is lib-agent-2's of the controller and its scene camera (DAOLib src/dao/Camera.h, dev/CAMERA.md), the
//! addresses in the code the exe's (`CameraControllerExplore::Update` 0x007714B0 and the scene camera's `Update`
//! 0x006C2C20).
//!
//! The zoom: the controller's setting z from -1 (tactical) to 1 (close), its scene zoom s = (z + 1) / 2 eased toward it, the
//! orbit's radius s x 3 + (1 - s) x 20 m. The close view is s from 0.75 up; zooming out past it goes all the way to the
//! tactical view (s = 0), zooming in from there back to s = 0.75 ([`view_switch`], 0x0076FBF0). Between, t = 1 - s / 0.75:
//! the pitch goes from the close one kept to 45 degrees ([`Camera::update_pitch`]), the pivot's height to 1.8 m, the field
//! of view from 60 to 42.5 degrees.

pub mod camera_rig;
#[cfg(test)]
mod contract;
pub mod look_latch;
pub mod near_fade;

use crate::input::bindings::NO_CURSOR_POINT;
use crate::math::angle::{DEGREES_PER_RADIAN, degrees_to_radians};
use crate::math::ease::{sine_ease, sine_ease_vector};
use crate::math::{Vec2, Vec3, legacy};
use std::f32::consts::FRAC_1_SQRT_2;

/// `g_closeDistance` (0x00C0E010): the orbit's radius at the close end, metres, which `CameraControllerExplore::Update`
/// (0x007714B0, 0x007714D0..0x007714D6) writes into the controller's +0x1C every frame.
pub const CLOSE_RADIUS: f32 = 3.0;
/// `g_farDistance` (0x00C0E00C): the orbit's radius at the tactical end, metres, which `CameraControllerExplore::Update`
/// (0x007714B0, 0x007714D9..0x007714DF) writes into the controller's +0x0C every frame.
pub const FAR_RADIUS: f32 = 20.0;
/// `CameraControllerExplore::s_closeViewZoom` (0x00C0DFFC): the eased zoom (-1 to 1) under which the view is the tactical one
/// (`UpdateViewSwitch` 0x0076FBF0), which is 0.75 on the scene's 0 to 1.
pub const CLOSE_VIEW_ZOOM: f32 = 0.5;
/// `CameraControllerExplore::s_tacticalPitchDegrees` (0x00C0E014): the tactical view's pitch, degrees from straight above.
pub const TACTICAL_PITCH: f32 = 45.0;
/// `CameraControllerExplore::s_closeViewPitchDegrees` (0x00C0E018): the pitch the close view resumes at, degrees.
pub const RESET_PITCH: f32 = 85.0;
/// `CameraControllerExplore::s_tacticalPivotHeight` (0x00C0E028): the pivot's height over the focus at the tactical view,
/// which `GetPivotOffset` (0x0076F6C6) blends the creature's toward in the band.
pub const TACTICAL_HEIGHT: f32 = 1.8;
/// `CameraControllerExplore::s_closeFieldOfView` (0x00C0E000): the close view's vertical field of view, degrees.
pub const FOV_CLOSE: f32 = 60.0;
/// `CameraControllerExplore::s_tacticalFieldOfView` (0x00C0E004): the tactical view's vertical field of view, degrees.
pub const FOV_TACTICAL: f32 = 42.5;
/// The area camera's near plane (`SceneCamera` creation, 0x0040AE60, through `SceneCamera::SetNearFar` 0x00537780 and
/// `ICameraInternal::SetNearFar` 0x00465670, read back by `GetNear` 0x00465750).
pub const AREA_NEAR: f32 = 0.15;
/// The half `ICameraInternal::ProjectToScreen` (0x00465BB0, the double at 0x00AE70F8) scales and shifts the projected x
/// and y by into the viewport.
pub const NDC_HALF: f32 = 0.5;
pub const SUBSTEP: f32 = 0.015;
/// The scene camera manager's longest step (0x00C038F4).
pub const MANAGER_STEP: f32 = 0.15;
/// Degrees of view turn per unit of the shake's offset: the double at 0x00B00610 that `FrameUpdate` (0x005D7560) multiplies it by.
pub const SHAKE_DEGREES: f32 = 50.0;

/// The wheel's step a notch over MouseZoomSensitivity (0x00C0E008), and the zoom keys' notches a second over it
/// (0x00B02CD0).
pub const ZOOM_STEP: f32 = 0.05;
pub const ZOOM_KEY_RATE: f32 = 5.0;

/// `UpdatePitch::s_closeViewMinPitchDegrees` (0x00C0E050) and `s_closeViewMaxPitchDegrees` (0x00C0E054): the close view's
/// pitch limits, degrees, which `UpdatePitch` (0x0076F1B0) hands the rig as radians each frame of the close view (the
/// products with the double at 0x00AF14C0, 0x0076F1DD and 0x0076F1EB, stored at the rig's +0xC and +8).
pub const PITCH_MIN: f32 = 30.0;
pub const PITCH_MAX: f32 = 150.0;
/// The orbit's lag: v += (60 rate - 20 v) h; a mickey's rate is dx x sensitivity x 0.04 x 0.05 / dt, at most 20.
const ORBIT_GAIN: f32 = 60.0;
const ORBIT_DAMP: f32 = 20.0;
pub const MICKEY: f32 = 0.04 * 0.05;
pub const ORBIT_RATE_MAX: f32 = 20.0;
/// Home and End: the tilt's rate (0x00AE7128).
pub const TILT_KEY_RATE: f32 = 0.4;

/// The pull-in capsule's radius (0x3E800000; 0.1 m tall, ground.rs), its mask (level geometry, placeables, trees), its speed
/// in (0x00C038E4), the release's top speed (0x00C038E0) and its gain a second (0x00C038D8; times 0x00C038DC in the band).
pub const PULL_RADIUS: f32 = 0.25;
pub const PULL_MASK: u32 = 0x1024;
/// The wide sphere test's radius scale (`CameraRig::IsSphereClear` 0x006C28B0, 10.0 at 0x00C038F0) and the ray's mask
/// (`IsTacticalViewClear` 0x0076F380, 32 where the call passes it).
const WIDE_SCALE: f32 = 10.0;
const TACTICAL_RAY_MASK: u32 = 0x20;
/// The seconds the close view's resume pitch eases over (`UpdatePitch` 0x0076F1B0, 0.1 at 0x00C0E01C).
const CLOSE_PITCH_EASE: f32 = 0.1;
/// `UpdatePitch`'s smallness (the float 1e-6 at 0x00B1D930, tested at 0x0076F2E6): a close pitch nearer its goal than this,
/// degrees, is put at the goal with no ease.
const CLOSE_PITCH_EPSILON: f32 = 1e-6;
/// The tactical pan's clearance sphere (`CameraRig::IsSphereClear` 0x006C28B0, not the wide one), metres.
pub const CLEAR_RADIUS: f32 = 0.25;
const PULL_IN: f32 = 15.0;
/// `ApplyPullInHit`'s smallness (0x006C32C0): the float 1e-6 at 0x00B107FC, under which the pulled place's squared move
/// (0x006C3452) or the want's difference from the pull (0x006C34D3) counts as none.
const PULL_EPSILON: f32 = 1e-6;
/// `ApplyPullInHit`'s back-move test: a move's dot with the look under the float 0.0 at 0x00B190A4 (0x006C34A7) is against it.
const PULL_BACK_DOT: f32 = 0.0;
const RELEASE_MAX: f32 = 15.0;
const RELEASE_GAIN: f32 = 10.0;
const RELEASE_BAND: f32 = 30.0;

/// How far under the party's highest member its height may be (0.25 x 20 m x cos 45: 0x00C0E00C, 0x00C0E014, 0x00C0E034).
const PARTY_MARGIN: f32 = 0.25 * 20.0 * FRAC_1_SQRT_2;
/// ScreenEdgePanningPixels (DebugOptions' default, 0x006F9140).
const EDGE_PIXELS: f32 = 1.0;
/// `s_arrowPanSpeed` (0x00C0E020): the arrows' and the screen's edge's pan, m/s (`PlayerPan` 0x007704AC).
pub const PAN_SPEED: f32 = 20.0;
/// `0x00770230`'s margin past a member's radius toward the focus (0x00C0E024).
const MEMBER_MARGIN: f32 = 0.5;
/// `PartyInView` (0x00770230) normalises the way from the trial focus to the last only above this length (its `1e-06` test).
const MIN_WAY: f32 = 1e-6;
/// The margins `ObjectScreenPosition` (0x0076EBE0) gives `IsObjectOnScreen`: none (it pushes 0, 0 at 0x0076EBE4).
const NO_MARGIN: [f32; 2] = [0.0; 2];
/// `KeepInView`'s margins on the screen: a hostile target's, of the client's width and height (0x00C0E030), and a selected
/// member's along the way the creature moved (0x00C0E02C).
const HOSTILE_MARGIN: f32 = 0.33;
const SELECTED_MARGIN: f32 = 0.25;
/// `EaseFocusBackToTarget` (0x0076F470): past this distance from the creature (the double at 0x00B03BF8) the focus is
/// not eased, and the ease's length is max(0.3, 0.6 (1 - d / 60)) s.
const BACK_FAR: f32 = 60.0;
/// `EaseFocusBackToTarget`'s `s_focusEaseSeconds` (0x00C0E044): the ease's length for a focus on the creature, seconds.
const FOCUS_EASE_SECONDS: f32 = 0.6;
/// `EaseFocusBackToTarget`'s `s_focusEaseMinSeconds` (0x00C0E048): the least length of the ease, seconds.
const FOCUS_EASE_MIN_SECONDS: f32 = 0.3;
/// `BeginFocusEase`'s `s_focusEaseMaxDistance` (0x00C0E04C): past this distance from the new creature a switch of control
/// begins no ease, metres.
const FOCUS_EASE_MAX_DISTANCE: f32 = 15.0;
/// `PullToParty`'s acceleration (0x00C0E038), m/s².
const PARTY_PULL: f32 = 30.0;
/// `PullToParty`'s least squared pan for a pull (the `1e-06` at 0x00B1D930, tested at 0x0076FE0D): under it the speed is zero.
const PAN_MIN_SQ: f32 = 1e-6;
/// The squared distance a member must be nearer than for `PullToParty` to choose it over member 0 (the float 65505 at
/// 0x00B07ECC, stored at 0x0076FE4E).
const NEAREST_START: f32 = 65505.0;
/// The step `ResetBehind` (0x00770FF0) gives the party's height ease (`EaseTacticalHeight` 0x00770030), seconds: the float
/// 65505 at 0x00B07ECC, loaded at 0x00771030; it closes any gap at once.
const RESET_HEIGHT_STEP: f32 = 65505.0;
/// The step `GameModeLoading::BeginFade` (0x006C60F0) gives the explore controller's update and the rig's: the float 65505
/// at 0x00B07ECC, loaded at 0x006C611D and 0x006C6130; it ends every ease at once.
pub const FADE_STEP: f32 = 65505.0;
/// The time the party's height ease closes the gap over (0x00C0E03C).
pub const PARTY_EASE: f32 = 0.33;
/// `EaseTacticalHeight`'s least gap (the `1e-06` at 0x00B1D930, compared at 0x007701BC): a party height nearer its goal
/// than this is put on it.
pub const PARTY_SNAP: f32 = 1e-6;
/// `UpdateTargetHeight`'s `s_targetHeightEaseSeconds` (the float at 0x00C11C30, loaded at 0x007EEAE3): the time the
/// pivot's height closes its gap to the creature's over, seconds. The value is the explore camera's first reading's
/// (commit 813ce14e, its constants read in the exe), whose step is this function's; no listing prints the data.
const TARGET_HEIGHT_EASE_SECONDS: f32 = 0.15;
/// `UpdateTargetHeight`'s least gap (the `1e-06` at 0x00B24554, compared at 0x007EEB0C): a pivot height nearer the
/// creature's than this is put on it.
const TARGET_HEIGHT_SNAP: f32 = 1e-6;

/// The roofs' fade over this long (seconds) when the cutoff's test changes.
pub const ROOF_FADE: f32 = 0.2;

/// The camera's flat forward: from the pivot away from the camera, the horizontal direction it looks along (the yaw is the
/// way from the pivot to the camera).
pub fn flat_forward(yaw: f32) -> Vec2 {
    Vec2::new(-yaw.cos(), -yaw.sin())
}

/// The camera's flat right, the horizontal direction to its right.
pub fn flat_right(yaw: f32) -> Vec2 {
    let forward = flat_forward(yaw);
    Vec2::new(forward.y, -forward.x)
}

/// `Vector3::FromSpherical` (0x004D4990): the point at `radius` from the origin, `yaw` from +x toward +y and `pitch` from
/// straight above (+z), the game's axes: r (sin p cos y, sin p sin y, cos p), multiplied in the exe's order (x is
/// r cos y then by sin p, 0x004D49E9 and 0x004D49F1; y is sin y by r then by sin p, 0x004D49FB and 0x004D49FD; z is
/// r cos p, 0x004D4A04). The orbit's place about its pivot. The exe writes it through the caller's Vector3 (0x004D49E3);
/// here it is returned.
pub fn from_spherical(radius: f32, yaw: f32, pitch: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    Vec3::new(
        radius * cos_yaw * sin_pitch,
        sin_yaw * radius * sin_pitch,
        radius * cos_pitch,
    )
}

/// The double the frame's substep length is compared with and taken off by (0x00B10818: `CameraRig::Update` 0x006C4CDB).
const SUBSTEP_DOUBLE: f64 = 0.015;

/// The lengths of the substeps `CameraRig::Update` (0x006C4C60) cuts a frame of `dt` seconds (already at most the manager's step)
/// into: 1 + trunc(dt / 0.015) of them (0x006C4CB2: `1 - ftol(dt / -0.015)`, the double at 0x00B10820), each the time left if that
/// is under 0.015 (0x006C4CDB), else the float 0.015 (0x00B107E8), the time left falling by 0.015 after each (0x006C4DE0). On a
/// whole multiple of 0.015 the last one is of no length. Every record's updater (blends, orbit) is given the same lengths.
pub fn substeps(dt: f32) -> impl Iterator<Item = f32> {
    let count = 1 - (f64::from(dt) / -SUBSTEP_DOUBLE) as i32;
    let mut left = dt;
    (0..count.max(0)).map(move |_| {
        let step = if f64::from(left) < SUBSTEP_DOUBLE {
            left
        } else {
            SUBSTEP
        };
        left = (f64::from(left) - SUBSTEP_DOUBLE) as f32;
        step
    })
}

/// The orbit's lag over the frame (at most the manager's 0.15 s) in the frame's [`substeps`]: v += (60 rate - 20 v) h, then
/// the angle by v h; the angle's change back.
pub fn lag(speed: &mut f32, rate: f32, dt: f32) -> f32 {
    let mut moved = 0.0;
    for h in substeps(dt.min(MANAGER_STEP)) {
        *speed += (ORBIT_GAIN * rate - ORBIT_DAMP * *speed) * h;
        moved += *speed * h;
    }
    moved
}

/// `CameraControllerExplore::GetViewBlend(true)` (0x0076EAB0) at the eased zoom `zoom` (-1 to 1): under
/// [`CLOSE_VIEW_ZOOM`], 1 - |zoom - (-1)| / |-1 - 0.5| (0x0076EB40..0x0076EB86, -1 the controller's tactical end +0x64),
/// the quotient and the difference from 1 taken wide and rounded once to a float; 0 at and above it, or for a NaN
/// (0x0076EB3E).
pub fn get_view_blend(zoom: f32) -> f32 {
    if zoom < CLOSE_VIEW_ZOOM {
        let span = (-1.0 - CLOSE_VIEW_ZOOM).abs();
        (1.0 - f64::from((zoom + 1.0).abs()) / f64::from(span)) as f32
    } else {
        0.0
    }
}

/// `UpdateViewSwitch` (0x0076FBF0) on the eased zoom `zc` and the setting: the setting and the view flag after, and whether
/// the pitch is kept (once: it keeps only over none). Under 0.5 with the setting under 0.5 too and the flag not yet set, the
/// setting snaps to -1 (0.5 at 0x00C0DFFC); under 0.5 with the flag set and the setting off -1, it comes up to at least 0.5.
/// The flag is `zc < 0.5` (0x0076FC92). So a setting below 0.5 does nothing until the eased zoom has followed it down, and
/// a notch back up before then keeps the close view.
pub fn view_switch(zc: f32, setting: f32, flag: bool) -> (f32, bool, bool) {
    if zc >= CLOSE_VIEW_ZOOM {
        (setting, false, false)
    } else if setting < CLOSE_VIEW_ZOOM && !flag {
        (-1.0, true, true)
    } else if setting > -1.0 && flag {
        (setting.max(CLOSE_VIEW_ZOOM), true, false)
    } else {
        (setting, true, false)
    }
}

/// The base update's pending zoom (0x007EEB70): each frame it moves the setting by dt, down from where it is at or over the
/// value asked for, up otherwise, and ends only past an end of the range, with the setting at that end: never at the value
/// asked for. So a value inside the range (no script asks one) is hovered about for good, the player's zoom shut out.
pub fn pending_zoom(setting: f32, pending: f32, dt: f32) -> (f32, Option<f32>) {
    if pending <= setting {
        let moved = setting - dt;
        if moved < -1.0 {
            (-1.0, None)
        } else {
            (moved, Some(pending))
        }
    } else {
        let moved = setting + dt;
        if moved > 1.0 {
            (1.0, None)
        } else {
            (moved, Some(pending))
        }
    }
}

/// A wheel notch's worth of the zoom (`AddWheelZoomIn` 0x007EDB60, `AddWheelZoomOut` 0x007EDB90): the message adds its notch
/// to the accumulator only while input 23 (`ControlCameraZoomIn`, the key held) is not down, for the out notch too (both
/// test 0x17).
pub fn wheel_notch(notch: f32, zoom_in_held: bool) -> f32 {
    if zoom_in_held { 0.0 } else { notch }
}

/// The scene's zoom eased toward the setting over the frame (the orbit, 0x006C2DB5-0x006C2E9A: at most the manager's 0.15 s,
/// in the frame's [`substeps`]): spd = min(spd + 20 |d| h, 2), s by min(spd h, |d|). On the -1 to 1 scale: s = (z + 1) / 2.
pub fn ease_zoom(zoom: &mut f32, speed: &mut f32, goal: f32, dt: f32) {
    for h in substeps(dt.min(MANAGER_STEP)) {
        let d = (goal - *zoom) / 2.0;
        if d.abs() < 1e-6 {
            *zoom = goal;
            *speed = 0.0;
        } else {
            *speed = (*speed + 20.0 * d.abs() * h).min(2.0);
            *zoom += (*speed * h).min(d.abs()) * d.signum() * 2.0;
        }
    }
}

/// What the platform does to the window's cursor clip: `ClipCursor` of the client area (winit's Confined) or
/// `ClipCursor(NULL)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorClip {
    Confined,
    None,
}

/// The platform's cursor clip state (`Eclipse::PlatformWin32`): `full_screen`, the +0x5F byte that `CreateMainWindow`
/// (0x00416760, 0x00416854) copies from the client options' +0x410, `VideoOptions.FullScreen` (its name given at
/// `CClientOptions::CClientOptions` 0x005E7DD0); `clipped`, the +0x5D byte that `ClipCursorToWindow` (0x00413900) sets and
/// `UnclipCursor` (0x004139A0) clears. The cursor held by the orbit (the platform's +0x5E, set by slot 13 0x00414630) is
/// the camera's `cursor_held`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub full_screen: bool,
    pub clipped: bool,
}

impl Platform {
    /// `Eclipse::PlatformWin32::ClipCursorToWindow` (0x00413900, the platform's vtable +0x2C): the cursor clipped to the
    /// window's client area (the window's rect less half the width's border on each side and below, and the client's height
    /// above that, 0x00413927-0x00413959: winit's Confined), unless the cursor is held, when the clip is kept for the
    /// hold's release in place of being applied (+0x5E, 0x0041395B: +0x34 to +0x40 written). The clip is marked set
    /// either way (+0x5D). The grab mode to apply, if any.
    pub fn clip_cursor_to_window(&mut self, held: bool) -> Option<CursorClip> {
        self.clipped = true;
        (!held).then_some(CursorClip::Confined)
    }

    /// `Eclipse::PlatformWin32::UnclipCursor` (0x004139A0, the platform's vtable +0x30): a clip of the platform's own (+0x5D)
    /// is let go (`ClipCursor(NULL)`) unless the cursor is held (+0x5E), and marked gone either way; with none, nothing. The
    /// grab mode to apply, if any.
    pub fn unclip_cursor(&mut self, held: bool) -> Option<CursorClip> {
        if !self.clipped {
            return None;
        }
        self.clipped = false;
        (!held).then_some(CursorClip::None)
    }

    /// `Eclipse::PlatformWin32::HoldCursor` (0x00414630, the platform's vtable +0x34): the orbit's hold (+0x5E) taken.
    /// Already held, nothing (0x00414636-0x0041463A). Else the cursor is clipped to the 1 x 1 rect at its place
    /// (`ClipCursor`, 0x004146A8-0x004146C3), the raw input device's point is written -1, -1 (`SetHeldCursorPoint`
    /// 0x0087DF00, 0x004146C9-0x004146E7: [`crate::input::bindings::held_cursor_point`] answers that from `held`), the
    /// cursor is hidden (`ShowCursor(FALSE)`, 0x004146EC) and the hold marked (0x004146F4). Whether the hold was taken
    /// here: the cursor is to be hidden and clipped where it is exactly then.
    ///
    /// Left to the window: the rect's place (0x00414640-0x004146A6, the device's client point moved to the screen by the
    /// window's rect, half its width's border and the client's height) is the cursor's own, which the window's lock
    /// keeps without the arithmetic; and the clip read into +0x34 (`GetClipCursor`, 0x00414663) is only read back by
    /// [`Self::release_cursor`] under the platform's own clip (+0x5D), where it is the client area.
    pub fn hold_cursor(&self, held: &mut bool) -> bool {
        !std::mem::replace(held, true)
    }

    /// `Eclipse::PlatformWin32::ReleaseCursor` (0x00414700, the platform's vtable +0x38): the orbit's hold (+0x5E) let go.
    /// With the platform's own clip set (+0x5D) the clip kept for the hold (+0x34: the client area, which `HoldCursor`
    /// 0x00414630 read with GetClipCursor or `ClipCursorToWindow` wrote while held) is given back, else none
    /// (0x00414709-0x00414717); the cursor is shown and the hold cleared (0x00414737-0x0041473F). Not held, nothing
    /// (0x00414703). The grab mode to apply, if any: the cursor is shown exactly when one is returned.
    ///
    /// Left to the window: the raw input device's point written back from +0x94, the last WM_MOUSEMOVE client point
    /// (`SetHeldCursorPoint` 0x0087DF00 on the device `Input::DeviceStates::Get` 0x00402C30 and `GetRawInputDevice`
    /// 0x004145A0 find, 0x0041471D-0x00414732). The window's cursor is that point, and
    /// [`crate::input::bindings::held_cursor_point`] answers it again once `held` is clear, so no copy is kept here.
    pub fn release_cursor(&self, held: &mut bool) -> Option<CursorClip> {
        std::mem::take(held).then_some(if self.clipped {
            CursorClip::Confined
        } else {
            CursorClip::None
        })
    }

    /// The cursor's part of `PumpMessages` (0x004147B0): the window's clip made again each frame when the platform is full
    /// screen (+0x5F set: vtable +0x2C, [`Self::clip_cursor_to_window`]), let go when it is not (+0x30,
    /// [`Self::unclip_cursor`]), 0x004147CB-0x004147DD.
    pub fn pump_cursor(&mut self, held: bool) -> Option<CursorClip> {
        if self.full_screen {
            self.clip_cursor_to_window(held)
        } else {
            self.unclip_cursor(held)
        }
    }

    /// The cursor's part of `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the window procedure, for `message`.
    /// `held` is the orbit's hold (+0x5E), let go here when the window is deactivated. The grab mode to apply, if any.
    ///
    /// - WM_MOVE (3), WM_SIZE (5) and WM_SETFOCUS (7): the cursor clipped to the window when full screen (+0x5F, vtable
    ///   +0x2C, 0x00414B70-0x00414B81), else nothing. WM_CREATE (1) shares the case and does nothing: it comes from
    ///   inside `MakeWindow`, before `CreateMainWindow` copies the option to +0x5F (0x00416854).
    /// - WM_ACTIVATE (6) to active: the same, the client options being there (0x00414A47-0x00414A5D, always here).
    /// - WM_ACTIVATE to inactive (wParam 0): the hold let go (vtable +0x38, `ReleaseCursor` 0x00414700, 0x00414A1D),
    ///   then the platform's clip let go (+0x30, `UnclipCursor` 0x004139A0, 0x00414A26).
    /// - WM_KILLFOCUS (8): the platform's clip let go (+0x30, 0x00414B8A).
    pub fn on_window_message(&mut self, message: WindowMessage, held: &mut bool) -> Option<CursorClip> {
        match message {
            WindowMessage::Move | WindowMessage::Size | WindowMessage::SetFocus | WindowMessage::Activate(true) => {
                self.full_screen.then(|| self.clip_cursor_to_window(*held)).flatten()
            }
            WindowMessage::Activate(false) => {
                // ReleaseCursor gives back the clip kept for the hold, or none, and shows the cursor; UnclipCursor, the
                // hold gone, then lets go of the platform's own clip.
                let released = self.release_cursor(held);
                self.unclip_cursor(false).or(released)
            }
            WindowMessage::KillFocus => self.unclip_cursor(*held),
        }
    }
}

/// The window messages whose handling in `OnWindowMessage` (0x00414970) touches the cursor's clip
/// ([`Platform::on_window_message`]). The rest of the window procedure:
///
/// - WM_MOUSEMOVE (0x200) and WM_MOUSELEAVE (0x2A3), the cursor point kept on the raw input device:
///   the app's `input::bindings::held_cursor_point`.
/// - WM_ACTIVATEAPP (0x1C)'s active byte (+0x61, 0x00414B4E, 0x00414B65): the app's `audio::audio_device::AppActive`.
/// - Bevy's and winit's, which own the window procedure here: WM_KEYDOWN and WM_KEYUP queued as key events
///   (`QueueKeyEvent` 0x00414860; Bevy's key messages, input/bindings.rs), WM_CHAR's characters other than 0 added to
///   the typed ones (0x00414D9F-0x00414DB3; Bevy's key text, `paragon_gui::keys::typed_characters`), the mouse captured
///   from the left button's press to its release (0x00414F82, 0x00414FB1), the cursor known to be in the client area
///   (+0x9C and the device's +0x178, set at WM_NCHITTEST's first client hit 0x00414A81-0x00414AC0 with the leave
///   tracked, cleared at WM_MOUSELEAVE: the window's cursor being there), the device's +0x29 set on activation
///   (0x00414A43), for which `PollKeyboard` (0x0087FCF0) drops that poll's keys and releases the held ones (Bevy
///   releases them as the focus goes), WM_DESTROY's `PostQuitMessage(0)` (0x004149F5; Bevy's exit when the window is
///   closed), and `DefWindowProcW` for the rest.
/// - Alt+Enter (WM_SYSKEYUP 0x105 with VK_RETURN, 0x00414E76-0x00414EE4): `VideoOptions.FullScreen` (+0x410) turned
///   over and `CommitOptionsMessage` sent to the client options: `panels::options::Options::toggle_full_screen` and
///   `commit_options_message`, from the app's ui/options_menu.rs. The platform's +0x5F ([`Platform::full_screen`]) is
///   not written by it: `CreateMainWindow` copies the option once (0x00416854).
///
/// Left, each for its reason:
///
/// - The developer console (WM_CHAR 0x00414C90-0x00414D95: the character at 0x00AF02C0 pushes the "Console" input
///   mode and sets the game's +0x1EE, every character goes to the console's slot +0xC, Enter or a newline pops the
///   mode, and an open console keeps the characters from the typed ones; WM_KEYDOWN 0x00414C19-0x00414C3D: the up
///   and down arrows to its slot +0x18). All of WM_CHAR's part is behind the game's +0x270 byte, which only the
///   command line's option at 0x00ADEB3C sets (`ProcessCommandLineOption` 0x00404B10, 0x00404F56); Paragon takes no
///   such option and has no console object ([`crate::interface::console`] runs its commands only), so the
///   console is never open and every character other than 0 is a typed one.
/// - The print-screen key's hot key (`RegisterHotKey` on activation, 0x00414B48, dropped on deactivation, 0x00414B5F;
///   WM_HOTKEY 0x312 the press of key 0xB7, 0x00415019-0x004150B6, and WM_KEYUP with VK_SNAPSHOT its release,
///   0x00414DD4-0x00414E4E, both through `SetPendingEvent` 0x00413840): a system hot key is a native call Paragon
///   does not make; the key's press and release are Bevy's, as every key's.
/// - WM_SYSCOMMAND's SC_KEYMENU (0xF100) swallowed (0x00414F6B) and WM_ERASEBKGND (0x14) swallowed while the game's
///   +0x1F0 is set (0x00414B9A): winit's window procedure, which Paragon cannot reach without native code.
/// - WM_NCHITTEST's first client hit also sets the window class's cursor (`SetCursor` of +0x90, 0x00414A9E) and asks
///   for the "standard" one (slot +0x3C, `SetCursorByName` 0x00415490, 0x00414AE3): input/cursor.rs asks for the
///   frame's cursor every frame, which the exe's modes do too, so the one set here lasts no longer than the frame.
/// - WM_COPYDATA (0x4A) of type 1, the content installer's completion handed to
///   `OnlineFeatures::HandleContentInstallerComplete` (0x004790D0): Paragon has no content installer to send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMessage {
    /// WM_MOVE (3).
    Move,
    /// WM_SIZE (5).
    Size,
    /// WM_ACTIVATE (6): active (wParam not 0) or not.
    Activate(bool),
    /// WM_SETFOCUS (7).
    SetFocus,
    /// WM_KILLFOCUS (8).
    KillFocus,
}

/// The edge of the client area's left and top, under which `GetCursorEdge` reads -1 (`CMP [ESP+4], 0x0; JG` at
/// 0x004139ED and 0x00413A1F: a coordinate under 1).
const CURSOR_EDGE_NEAR: i32 = 1;
/// What `GetCursorEdge` takes off the back buffer's width and height for the right and bottom edge (`SUB EAX, 0x1` at
/// 0x00413A13 and 0x00413A43).
const CURSOR_EDGE_FAR: i32 = 1;

/// `Eclipse::PlatformWin32::GetCursorEdge` (0x004139C0): which edge of the window the cursor is at, from its client point
/// (`GetCursorPos` then `ScreenToClient` on the window +0x48; `None`, the exe's false, where either fails). Each axis is
/// -1 under 1, 1 from the back buffer's width (graphics slot 0x40) or height (slot 0x3C) less 1, else 0: [x, y], y down.
pub fn get_cursor_edge(client: Option<[i32; 2]>, back_buffer: [i32; 2]) -> Option<[i32; 2]> {
    let edge = |v: i32, size: i32| {
        if v < CURSOR_EDGE_NEAR {
            -1
        } else {
            i32::from(v >= size - CURSOR_EDGE_FAR)
        }
    };
    client.map(|[x, y]| [edge(x, back_buffer[0]), edge(y, back_buffer[1])])
}

/// Where the screen's edge pans (ReadInput 0x007EE515-0x007EE5D6, its own test of the cursor against the client
/// rectangle, not `GetCursorEdge`): x -1 within the pixels of the left edge, 1 of the right; y 1 of the
/// top, -1 of the bottom (in the window's physical pixels, as the game's client rectangle).
pub fn edge_pan(at: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let near = |v: f32, max: f32| {
        if v < EDGE_PIXELS {
            -1.0
        } else if v > max - EDGE_PIXELS - 1.0 {
            1.0
        } else {
            0.0
        }
    };
    [near(at[0], size[0]), -near(at[1], size[1])]
}

/// The arrows' pan (`CameraControllerBase::ReadInput` 0x007EDC60, 0x007EDC85-0x007EDD46): inputs 21 and 22
/// (`ControlCameraLeft`/`Right`) give x, -1 for left, which wins with both down; 19 and 20 (`ControlCameraUp`/`Down`)
/// give y, 1 for up, which wins with both down. Any of the four down is a pan (the flag that keeps the screen's edge out).
pub fn read_input_pan(left: bool, right: bool, up: bool, down: bool) -> [f32; 2] {
    let pick = |first: bool, second: bool, sign: f32| {
        if first {
            sign
        } else if second {
            -sign
        } else {
            0.0
        }
    };
    [pick(left, right, -1.0), pick(up, down, 1.0)]
}

/// The frame's zoom as `CameraControllerBase::ReadInput` (0x007EDC60) gives it to the base update's `ApplyZoomDelta`, in
/// notches: none while the orbit's drag moves the mouse's y this frame (`pitch_mickeys`, input 12 read only latched with
/// the act button held outside the tactical view: 0x007EE15E skips the zoom); else the zoom-in key held (input 23)
/// MouseZoomSensitivity x dt x 5 (0x007EE1E7, 5.0 at 0x00B02CD0), else the zoom-out key (24) as much the other way
/// (0x007EE220), else the wheel's notches gathered (+0x44, 0x007EE245). A held key leaves the wheel out.
///
/// Left: the tactical view's zoom by the drag (0x007EE1B0, the y rate negated into the zoom) needs vertical mickeys in
/// that view, which only input 13 gives (0x007EDFD1) and only with input 15 up; input 15 is bound to the act button
/// with any modifiers (input/tables.rs), so it is down throughout the drag.
pub fn read_input_zoom(
    wheel: f32,
    zoom_in: bool,
    zoom_out: bool,
    pitch_mickeys: f32,
    sensitivity: f32,
    dt: f32,
) -> f32 {
    if pitch_mickeys != 0.0 {
        0.0
    } else if zoom_in {
        sensitivity * dt * ZOOM_KEY_RATE
    } else if zoom_out {
        -dt * sensitivity * ZOOM_KEY_RATE
    } else {
        wheel
    }
}

/// The screen's edge's pan (`CameraControllerBase::ReadInput` 0x007EDC60, 0x007EE515-0x007EE662): only with no arrow
/// down (`arrows` zero), the edge panning on (`allowed`: ScreenEdgePanning, its pixels above 0, the mode's gate) and the
/// middle button up; then [`edge_pan`] of the cursor `(at, size)`, and nothing with no cursor (0x007EE662). The arrows'
/// pan, when there is one, is the answer.
pub fn read_input_edge_pan(
    arrows: [f32; 2],
    allowed: bool,
    middle: bool,
    cursor: Option<([f32; 2], [f32; 2])>,
) -> [f32; 2] {
    if arrows != [0.0; 2] {
        return arrows;
    }
    match cursor {
        Some((at, size)) if allowed && !middle => edge_pan(at, size),
        _ => [0.0; 2],
    }
}

/// An orbit rate from a frame's mickeys (`CameraControllerBase::ReadInput` 0x007EDC60, 0x007EE0D6-0x007EE18F): the whole
/// mickeys x MouseSensitivity x 0.04 (0x00B24560) x 0.05 (0x00AF70B0) / dt, clamped to [-20, 20] (0x00B24558).
///
/// Left: the pad's branch (0x007EE0A8, 0x007EE0B8: inputs 7 and 8, `ControlCameraYaw` and `ControlCameraZoom`, cubed
/// through the gains at 0x00C11C28 and 0x00C11C2C in place of the mouse and the keys) is never taken, Paragon reading no
/// pad, so both inputs are 0; nor is it for a frame of 1e-6 s or less (0x007EE0C7, 0x00B24554), the host's dt being at
/// least 1e-4 (explore.rs `controls`). The byte +0x59 goes with it: here only the pad's zoom sets it (0x007EDDA2), so
/// its clears (0x007EE269, 0x007EE511) change nothing.
pub fn read_input_rate(mickeys: f32, sensitivity: f32, dt: f32) -> f32 {
    (mickeys.round() * MICKEY * sensitivity / dt).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX)
}

/// The turn's and the tilt's rates past the mouse and the keys' turn (`CameraControllerBase::ReadInput` 0x007EDC60):
/// InvertXAxis negates the turn (0x007EE497), InvertYAxis the tilt (0x007EE4B9); then Home (input 9) adds
/// [`TILT_KEY_RATE`] to the tilt, else End (input 10) takes it away (0x007EE4C3-0x007EE50F).
pub fn read_input_tilt(rates: [f32; 2], invert: [bool; 2], home: bool, end: bool) -> [f32; 2] {
    let [mut x, mut y] = rates;
    if invert[0] {
        x = -x;
    }
    if invert[1] {
        y = -y;
    }
    if home {
        y += TILT_KEY_RATE;
    } else if end {
        y -= TILT_KEY_RATE;
    }
    [x, y]
}

/// The party's height the tactical view looks at (0x00770030): max(the highest member's z less [`PARTY_MARGIN`], the
/// members' mean z); none without members.
pub fn party_height(members: &[(Vec3, bool)]) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let top = members.iter().map(|m| m.0.z).fold(f32::MIN, f32::max);
    let mean = members.iter().map(|m| m.0.z).sum::<f32>() / members.len() as f32;
    Some((top - PARTY_MARGIN).max(mean))
}

/// What the engine's physics answers the pull-in (the scene's `camera_sweep` and `ray_clear`).
pub trait Sweeps {
    /// A capsule of `radius` (0.1 m tall) swept from `from` to `to` under `mask`: the first touch, if any.
    fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3>;
    /// Whether the ray from `from` to `to` hits nothing under `mask`.
    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool;
    /// Whether a sphere of `radius` at `at` meets nothing under `mask` (`World::OverlapSphereNearest` 0x006493E0, the
    /// scene's slot +0x30).
    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool;
}

/// The scene camera's collision mode (`CameraRig` +0x30, written by `SetCollisionMode` 0x006C2890), which the rig's update
/// (`CameraRig::Update` 0x006C4C60) runs the pull-in by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionMode {
    /// 0: nothing cast (the far end in a level of rooms; the loading mode's).
    Rooms = 0,
    /// 1: the close view's capsule sweep and its held release.
    Close = 1,
    /// 2: the band between, nothing cast and the release's gain the band's.
    Band = 2,
    /// 3: the tactical end's sphere test of the camera's place.
    Tactical = 3,
}

/// The explore camera's state: one source of truth for the game's camera (the controller's and the scene camera's fields).
#[derive(Clone, Debug)]
pub struct Camera {
    /// Whether the game's explore camera is wanted, else the free camera of the level viewer.
    pub on: bool,
    pub yaw: f32,
    /// The rig's pitch, radians from straight above (`CameraRig::SetPitch` takes radians; the controller's own pitches are
    /// degrees and are turned by the double at 0x00AF14C0 as they are handed over).
    pub pitch: f32,
    /// The rig's far pitch (+0x50), radians: the pitch last handed to `CameraRig::SetPitch` (0x006C2BC0), which writes it
    /// with [`Camera::pitch`]; the mouse's tilt moves only the latter, so in the close view the two part. The tactical
    /// view's test of [`Camera::get_orbit_place`] reads it (`OrbitFarOffset` 0x006C29D0).
    /// `CameraRig::StartOrbit` (0x006C4790) also writes it, with the rig's pitch as the orbit last left it (+0x20,
    /// 0x006C49E5), when `ApplyOrbit` (0x0076EFA0, [`Camera::apply_orbit`]) starts the orbit anew in the first explore
    /// update after a switch of mode cleared the rig's records (`SwitchMode` 0x00641D30, 0x00641E7E).
    pub far_pitch: f32,
    /// The controller's zoom setting (-1 tactical to 1 close, the +0x48), and the scene's zoom eased toward it: `zoom` is
    /// `CameraControllerBase::Zoom` (0x007EE7E0), the scene's 0..1 zoom mapped back onto the setting's range.
    pub zoom: f32,
    pub setting: f32,
    pub zoom_speed: f32,
    /// The rig holds no orbit record in this update's base step: a switch of mode released it (`ClearBehaviours`
    /// 0x006C4410) and [`Camera::apply_orbit`] has started it anew for this update. `SetZoom` (0x006C2BF0) then writes the
    /// rig's zoom itself, which [`Camera::zoom_frame`] does and clears this.
    pub orbit_new: bool,
    /// A script's zoom pending (SetZoomLevel; the controller's +0x50, -9999 none).
    pub zoom_pending: Option<f32>,
    /// The view flag (+0x90, `IsTacticalView` 0x0076EF10): the eased zoom was under `CLOSE_VIEW_ZOOM` at the last switch.
    pub tactical_view: bool,
    /// The close pitch kept as the view went out (+0x98, 65505 none), degrees: the rig's pitch times the double at
    /// 0x00AF0E50 (`UpdateViewSwitch` 0x0076FBF0, the `FMUL` at 0x0076FC44).
    pub pitch_kept: Option<f32>,
    /// The pitch the close view resumes at (+0x94, degrees): 85, eased toward 45 while the tactical view is blocked
    /// (`UpdatePitch` 0x0076F1B0, which hands it on as +0x20 to the orbit's blend).
    pub close_pitch: f32,
    /// The mouse's pitch locked (+0x5C): `SetPitchLockForView` (0x0076EA90) sets it to the view flag at each switch, and the
    /// band's pitch while the close pitch is kept clears it.
    pub pitch_lock: bool,
    /// The area is a level of rooms (+0x9D, `IsCurrentAreaRoomLevel` at `SyncZoomToScene` 0x0076FD70): its tactical camera
    /// casts no collision and its pan is not tested.
    pub room_level: bool,
    /// The rig's collision mode (`CameraRig` +0x30), as the explore update last wrote it ([`Camera::update_collision_mode`],
    /// 0x0076F0B0), which the rig's update runs the pull-in by ([`Camera::pull_in`]). It starts as the close view's, the
    /// mode that update writes at the zoom a camera starts with.
    pub collision_mode: CollisionMode,
    /// The tactical view is blocked (+0x9E): the zoom was taken back to 0.5 because the camera's place met the level, and
    /// stays out of the tactical view until `ReleaseBlockedTactical` (0x0076FBC0) finds the wide test clear.
    pub view_blocked: bool,
    /// The scene flagged the tactical camera's place as in the level (+0x26, `FlagControllerBlocked` 0x006C2930 from
    /// `UpdateTacticalCollision` 0x006C3180): lets a zero change of the zoom through, and is cleared by any change.
    pub zoom_blocked: bool,
    /// `OnZoomChanged`'s tutorial event 0x429 is due (0x007EE6F8..0x007EE733): the host sends it to the training tutorial
    /// ([`Camera::take_zoom_event`]).
    pub zoom_event: bool,
    /// The tactical view's pan over the ground (the game's x and y), as the view's tests last kept it: the focus's offset
    /// (`GetFocusOffset` 0x0076EBB0, the controller's +0xF0 and +0x100 summed).
    pub pan: Vec2,
    /// The pan's height (its z lane, +0x108), which [`Camera::pan`] leaves out: `PullToParty` (0x0076FDD0) moves it along
    /// with x and y, the way to the member being 3D (0x0077000C); `ClearPan` zeroes it; its square counts in the pull's
    /// least pan (0x0076FE01); and the focus takes it ([`Camera::update_focus`]).
    pub pan_rise: f32,
    /// The pan the player's input asks for this frame (an arrow, the screen's edge or the middle button's grab, without the
    /// act button): the frame's `TacticalStep` goes to `PlayerPan` with it, and takes it.
    pub pan_wanted: Option<Vec2>,
    /// The controlled creature's place last frame (the controller's +0x80, written at the end of `UpdateFocus`).
    pub target_was: Option<Vec2>,
    /// `PullToParty`'s speed back toward the party (the controller's +0xEC), m/s.
    pub pull_party: f32,
    /// The pivot's height, eased to the creature's (`CameraControllerBase::GetPivotOffset` 0x007EDC40 gives it as (0, 0, h)).
    pub height: f32,
    /// The party's height the tactical blend takes the focus to (the controller's +0xE8), eased. The constructor starts it
    /// at 0 (`CameraControllerExplore` 0x0076F890, 0x0076FA3A), from which the steps ease it ([`Camera::step_party_height`],
    /// the explore reset's a step of 65505 s, [`Camera::target_entered`]); none would be a party at its height at once.
    pub party_z: Option<f32>,
    /// The orbit's yaw and pitch speeds, and the A/D turn's ramp.
    pub yaw_speed: f32,
    pub pitch_speed: f32,
    pub turn_ramp: f32,
    /// The window's cursor is hidden and held for the orbit (PlatformWin32's +0x5A).
    pub cursor_held: bool,
    /// The middle button's grab of the tactical view: its anchor, a pixel of the window as the cursor's input gives them
    /// (the ints +0xE0, +0xE4), and the pan without the drag (+0x100); none is the controller's no-drag point.
    pub grab: Option<([i32; 2], Vec2)>,
    /// The cursor's pixel this frame (`Input::AxisPair` 0x00892670 of input 43, `CursorPosition`), which `PlayerPan`
    /// (0x007703F0) reads to start the grab again where a pan is refused (0x0077075A..0x0077078F):
    /// [`NO_CURSOR_POINT`] without a cursor.
    pub pan_cursor: [i32; 2],
    /// The frame's asked pan ([`Camera::pan_wanted`]) is the arrows' or the screen's edge's, not the middle button's drag:
    /// the byte +8 of the pan `TacticalStep` (0x00771060) hands `PlayerPan` (0x007703F0, tested at 0x007704A2).
    pub pan_arrows: bool,
    /// #34: the ease to the newly controlled creature: from where, how far through and how long.
    pub easing: Option<(Vec3, f32, f32)>,
    /// The ease's place as last stepped (the controller's +0x160): where a new ease begins while one runs
    /// (`BeginFocusEase` 0x007707D0).
    pub eased_at: Option<Vec3>,
    /// The ease's height ramp (the controller's `FloatRamp` +0x190, begun with the ease by `BeginFocusEase` 0x007707D0): from
    /// which height, how far through and how long; while it runs the pivot's height is its value, not [`Camera::height`]
    /// (`GetPivotOffset` 0x0076F640).
    pub height_ramp: Option<(f32, f32, f32)>,
    /// The ramp's value as last stepped (+0x19C): where a new ramp begins while an ease runs.
    pub ramped: f32,
    /// #151: the pull-in, metres from the orbit's place toward the pivot (+0x34), the release's speed (+0x38), and where the
    /// camera was last placed (+0x70). `CameraRig::Update` (0x006C4C60) copies +0x70 over the orbit's place +0x80 before
    /// the records run (0x006C4C96), so this is also the place the next frame's trail swings about ([`Camera::update_orbit`]).
    pub pull: f32,
    pub release: f32,
    pub placed: Option<Vec3>,
    /// The orbit's focus this frame (the controller's +0x70, written by `UpdateFocus` 0x00771250), the followed creature's
    /// place and the pan, or the ease; the roof fade's test. `GetFocus` (0x0076EC30) hands it on.
    pub focus: Option<Vec3>,
    /// The rig's trail behind a creature walking a path (`CameraRig` +0 and +4, [`Trail`]).
    pub trail: Trail,
    /// This frame's turn of the orbit (the yaw's change [`Camera::orbit_frame`] made), which the trail adds to its own.
    pub turned: f32,
    /// The rig's vertical field of view (`CameraRig` +0xA0), degrees, as the explore update last set it
    /// ([`Camera::update_field_of_view`], 0x0076F120, through `CameraRig::SetFOV` 0x006C4B20 with 0 seconds).
    pub fov: f32,
}

/// The rig's trail behind a creature that walks a click's path (`CameraRig::UpdateOrbit` 0x006C2C20, its tail at 0x006C2F2E).
/// While `following` the orbit's yaw is not the rigid one (the stored yaw and this frame's turn) but the azimuth of the
/// camera's last place about the creature's new centre (plus the turn), so the camera stays where it was and swings round the
/// creature as it walks away: it trails it. The state is the rig's byte +0 and float +4 (a countdown, negative for none).
/// - `CCCreature::UpdateMovement` (0x006BB890): the controlled creature's movement controller answering false clears both
///   ([`Trail::clear`]); answering true, with path points, not driven (+0xB24) and the trail not on and no countdown,
///   starts the countdown at 0.5 s (0x00B0F28C, [`Trail::arm`]).
/// - `CameraControllerBase::ReadInput` (0x007EDC60, at 0x007EE460) clears them on a latched orbit drag or while the controller's
///   slot 2 (`IsTacticalCamera` 0x0076EF50, the view flag equal to 1) holds; `PlayerSteering::UpdateDirection` (0x00763CD0) on
///   any key direction.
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

    /// The orbit's update of the countdown in one substep of `dt` (0x006C2F46..0x006C2F76): a countdown not negative runs
    /// down by `dt`, and passing below 0 turns the trail on. Whether the camera trails in this substep.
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

/// The three quarters of a turn `TurnBehind` adds to the creature's bearing (the double 270.0 at 0x00B10808, the `FADD`
/// at 0x007EE8AE): the bearing counts from +y, the yaw from +x, and the camera stands on the far side from the creature's
/// forward.
const BEHIND_TURN_DEGREES: f32 = 270.0;

/// `CameraControllerBase::TurnBehind` (0x007EE880): the rig's yaw that puts the camera behind a creature whose orientation
/// (+0x130) is `forward`. Its bearing (`Vector3::ToAngle` 0x004EE570) plus [`BEHIND_TURN_DEGREES`] is rounded to a float
/// (0x007EE8B4), wrapped into 0..360 (`Angle::Wrap` 0x004EDD70, the 0 and 360 pushed at 0x007EE891..0x007EE8A5), and
/// turned to radians by the double at 0x00AF14C0 and rounded again (0x007EE8D2..0x007EE8D8) for `CameraRig::SetYaw`
/// (0x006C2B90).
pub fn turn_behind(forward: Vec3) -> f32 {
    let degrees = crate::math::angle::wrap_degrees(forward.to_angle() + BEHIND_TURN_DEGREES, 0.0, 360.0);
    degrees_to_radians(degrees)
}

/// The yaw of the trailing camera: the azimuth about `pivot` of the place the camera was last put at (`previous`), plus this
/// frame's `turned` (`ToSpherical` of the old place about the new centre, the turn added, `FromSpherical`, `atan2`).
pub fn trail_yaw(previous: Vec3, pivot: Vec3, turned: f32) -> f32 {
    (previous.y - pivot.y).atan2(previous.x - pivot.x) + turned
}

/// The controllers' constructors (`CameraControllerExplore` 0x0076F890, `CameraControllerBase` 0x007EE9B0): the state a new
/// process starts with, the setting at the close end and the kept pitch none.
impl Default for Camera {
    fn default() -> Self {
        Self {
            on: false,
            yaw: 0.0,
            pitch: degrees_to_radians(RESET_PITCH),
            far_pitch: degrees_to_radians(RESET_PITCH),
            zoom: 1.0,
            setting: 1.0,
            zoom_speed: 0.0,
            orbit_new: false,
            zoom_pending: None,
            tactical_view: false,
            pitch_kept: None,
            close_pitch: RESET_PITCH,
            pitch_lock: false,
            room_level: false,
            collision_mode: CollisionMode::Close,
            view_blocked: false,
            zoom_blocked: false,
            zoom_event: false,
            pan: Vec2::ZERO,
            pan_wanted: None,
            target_was: None,
            pull_party: 0.0,
            pan_rise: 0.0,
            // `CameraControllerBase` (0x007EE9E1): +0x2C is 0, where `UpdateTargetHeight` (0x007EEA70) eases it from.
            height: 0.0,
            // 0x0076FA3A: +0xE8 is 0 (the FLDZ of 0x0076F8FF still on the stack).
            party_z: Some(0.0),
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            turn_ramp: 0.0,
            cursor_held: false,
            grab: None,
            pan_cursor: NO_CURSOR_POINT.into(),
            pan_arrows: false,
            easing: None,
            eased_at: None,
            height_ramp: None,
            ramped: 0.0,
            pull: 0.0,
            release: 0.0,
            placed: None,
            focus: None,
            trail: Trail::default(),
            turned: 0.0,
            // What `UpdateFieldOfView` (0x0076F120) gives at the starting zoom of 1, the close view's.
            fov: FOV_CLOSE,
        }
    }
}

/// What a frame's input asks of the zoom: the wheel's and keys' notches, the mouse's zoom sensitivity, and whether a
/// conversation is playing (which drops the player's input).
#[derive(Clone, Copy, Debug)]
pub struct ZoomInput {
    pub notches: f32,
    pub sensitivity: f32,
    pub dialogue: bool,
}

impl Camera {
    /// `IsTacticalView` (0x0076EF10): the view flag (+0x90), set as the eased zoom falls under [`CLOSE_VIEW_ZOOM`] at the
    /// view's switch ([`view_switch`]) and clear again from above it.
    pub fn is_tactical_view(&self) -> bool {
        self.tactical_view
    }

    /// The scene's zoom s, 0 tactical to 1 close.
    pub fn scene(&self) -> f32 {
        (self.zoom + 1.0) / 2.0
    }

    /// How far into the tactical blend: 0 in the close view, 1 at the tactical view (`GetViewBlend(true)` 0x0076EAB0; its
    /// other way, toward the close view, only scales the sideways term `UpdateFocus` multiplies by the unwritten zero).
    pub fn toward_tactical(&self) -> f32 {
        get_view_blend(self.zoom)
    }

    /// `CameraControllerExplore::UpdateFieldOfView` (0x0076F120): the rig's field of view ([`Camera::fov`]) set at once
    /// (`CameraRig::SetFOV` 0x006C4B20, 0 seconds). At or above [`CLOSE_VIEW_ZOOM`] of the eased zoom it is [`FOV_CLOSE`]
    /// (the `FCOMPP` at 0x0076F137, `TEST AH,0x41`); under it, or for a NaN, it is `(1 - t) x FOV_CLOSE + FOV_TACTICAL x t`,
    /// `t` being `GetViewBlend(true)` ([`get_view_blend`], 0 for a NaN), worked wide and rounded once to a float
    /// (0x0076F17A..0x0076F194).
    ///
    /// Left: `SetFOV` with 0 seconds also removes the rig's field-of-view blend (`RemoveBehaviour(5, 3)`, 0x006C4B3E).
    /// The explore camera keeps no blend records here (the app places it from this state each frame, and the only timed
    /// field-of-view blends, the paperdoll's 0x007B38A0, are a separate render's), so there is none to remove.
    pub fn update_field_of_view(&mut self) {
        self.fov = if self.zoom >= CLOSE_VIEW_ZOOM {
            FOV_CLOSE
        } else {
            let t = f64::from(get_view_blend(self.zoom));
            ((1.0 - t) * f64::from(FOV_CLOSE) + f64::from(FOV_TACTICAL) * t) as f32
        };
    }

    /// `CameraControllerExplore::IsPanDragging` (0x0076EF60): the middle button's grab is anchored, its anchor (+0xE0,
    /// +0xE4) off the no-drag point (0x00BF4D84, 0x00BF4D88), which [`Camera::grab`] keeps as none.
    pub fn is_pan_dragging(&self) -> bool {
        self.grab.is_some()
    }

    /// `ClearPan` (0x0076EC00): no pan. It writes the drag offset (+0xF0..+0xF8) and the pan (+0x100..+0x108) and nothing
    /// else (0x0076EC02..0x0076EC20): the frame's asked pan is an argument of `TacticalStep`, not state it could drop
    /// ([`Camera::pan_wanted`]), and a grab keeps the pixel it began at (+0xE0, +0xE4), its pan of then being the zero it
    /// is now.
    pub fn clear_pan(&mut self) {
        self.pan = Vec2::ZERO;
        self.pan_rise = 0.0;
        if let Some(grab) = &mut self.grab {
            grab.1 = Vec2::ZERO;
        }
    }

    /// `CameraControllerExplore::PlayerPan` (0x007703F0), the arrows' and the screen's edge's pan (the pan's byte +8 set,
    /// 0x007704AC..0x0077052C): the asked pan for this frame, `way` along the camera's flat right (x) and forward (y)
    /// (+0x120, +0x110, which `TacticalStep` 0x00771060 makes of the rig's turn) at [`PAN_SPEED`] for `dt`. Each of
    /// `way` is scaled by the speed's step first, so a diagonal is not normalised, and the right's share is summed
    /// before the forward's, then the pan (`ADDPS` 0x00770524, 0x0077052C).
    ///
    /// The move is the pan's own (+0x100): a grab's anchor (+0xE0) and drag (+0xF0) are not touched, so a middle button
    /// held through the arrows drags on from where it was anchored ([`tactical_step`] gives the grab's pan the move).
    ///
    /// Left: the sum is of [`Camera::pan`], the drag folded in, where the exe adds the drag last (0x00770701), which can
    /// round the last bit differently while a grab is on.
    pub fn player_pan_arrows(&mut self, way: [f32; 2], dt: f32) {
        let (forward, right) = (flat_forward(self.yaw), flat_right(self.yaw));
        let step = PAN_SPEED * dt;
        let (x, y) = (way[0] * step, step * way[1]);
        self.pan_arrows = true;
        self.pan_wanted = Some(right * x + forward * y + self.pan);
    }

    /// `CameraControllerExplore::PlayerPan` (0x007703F0), the middle button's drag (the pan's byte +8 clear,
    /// 0x00770534..0x007706B0): the asked pan for this frame, the cursor at the window's pixel `cursor` (input 43) and the
    /// mouse moved `mouse`, the movement's ints (inputs 17 and 18, whose negation `ReadInput` 0x007EDC60 hands the pan
    /// once the button's hold is latched, and nothing before). `ground` is the point of the plane through the last focus
    /// (+0x70, its normal up) under a pixel: `IntersectSegment` (0x004D4300) of the scene camera's ray there (its slot
    /// +0x44).
    ///
    /// - With the mouse still (both 0, 0x00770497..0x0077049C) the drag and the anchor are left as they were: the asked pan
    ///   is the pan.
    /// - A grab not yet anchored (+0xE0 and +0xE4 the no-drag point) is anchored at the cursor less the pan's input, which
    ///   is the cursor plus the movement (0x007705BD..0x007705D0), so its first frame already drags.
    /// - The drag is the ground under the anchor less the ground under the cursor (0x0077069E..0x007706AD), on the pan the
    ///   grab holds.
    ///
    /// Left: `IntersectSegment`'s points start at zero (0x00770620), so a ray that does not meet the plane counts as the
    /// origin; here `ground` answers none and the pan is asked as it is. The tactical view looks down at
    /// [`TACTICAL_PITCH`], which keeps a pixel's ray off the horizontal.
    pub fn player_pan_drag(&mut self, cursor: [i32; 2], mouse: [i32; 2], ground: impl Fn([i32; 2]) -> Option<Vec2>) {
        self.pan_arrows = false;
        self.pan_wanted = Some(self.pan);
        if mouse == [0, 0] {
            return;
        }
        let start = [cursor[0] + mouse[0], cursor[1] + mouse[1]];
        let (anchor, from) = *self.grab.get_or_insert((start, self.pan));
        if let (Some(a), Some(b)) = (ground(anchor), ground(cursor)) {
            self.pan_wanted = Some(from + (a - b));
        }
    }

    /// `CameraControllerExplore::UpdateFocus` (0x00771250) after its `TacticalStep` ([`tactical_step`], 0x007712B3): the
    /// orbit's focus for the frame, the controlled creature at `live`, `dt` the frame's seconds.
    /// - The focus's ease is stepped (`StepFocusEase` 0x0076FB60, [`Camera::step_ease`]; its height ramp is
    ///   [`Camera::step_height_ramp`]). While it runs (+0x188, 0x007712C7) the focus is the ease's place (+0x160), with
    ///   no pan and no party's height.
    /// - Else it is the creature's place plus the focus offset (`GetFocusOffset` 0x0076EBB0: the pan and its height,
    ///   0x007712EB..0x007712F5); under [`CLOSE_VIEW_ZOOM`] of the eased zoom (`Zoom` 0x007EE7E0, the `FCOMPP` at
    ///   0x00771310: at or above it, or a NaN, skips) its height is `(1 - t) x z + party x t`, `t` being `GetViewBlend(true)`
    ///   ([`Camera::toward_tactical`]) and the party's height +0xE8 ([`Camera::party_z`]), worked wide and stored as a
    ///   float once (0x0077132A..0x0077133E).
    ///
    /// The focus is kept (+0x70, 0x00771479; [`Camera::focus`]) and the creature's place as the last target's (+0x80,
    /// 0x0077148F; [`Camera::target_was`]).
    pub fn update_focus(&mut self, live: Vec3, dt: f32) -> Vec3 {
        let focus = self.step_ease(live, dt).unwrap_or_else(|| {
            let mut base = Vec3::new(live.x + self.pan.x, live.y + self.pan.y, live.z + self.pan_rise);
            if self.zoom < CLOSE_VIEW_ZOOM {
                let t = f64::from(self.toward_tactical());
                // The party's height is always some: the constructor's 0 (0x0076FA3A), then the eases' steps.
                if let Some(party) = self.party_z {
                    base.z = ((1.0 - t) * f64::from(base.z) + f64::from(party) * t) as f32;
                }
            }
            base
        });
        self.focus = Some(focus);
        self.target_was = Some(Vec2::new(live.x, live.y));
        focus
    }

    /// After a conversation the zoom is snapped to the setting (CAMERA.md "After a conversation", `GameModeDialog::Leave`):
    /// `SyncZoomToScene` (0x007EE980, explore's 0x0076FD70), the scene's zoom set from [`Camera::normalized_setting`].
    ///
    /// The sync also writes the creature's position over the previous-target position (+0x80, `MOVAPS` 0x0076FD9F), so the
    /// first update after it sees the target not having moved: `target_was` is cleared, which reads as no move (the focus
    /// update writes it again, explore.rs); the creature's position at the sync and at that update differ by one frame's step.
    pub fn snap_zoom(&mut self) {
        self.zoom = self.setting;
        self.zoom_speed = 0.0;
        self.target_was = None;
    }

    /// The explore update's order (0x007714B0): the view's switch (0x0076FBF0), then the base update's input and zoom. A
    /// wheel notch is a message adding one to the controller's +0x44 (0x0070BD70/0x0070BD90, see [`wheel_notch`]), the keys
    /// held MouseZoomSensitivity x dt x 5 of them (ReadInput 0x007EE1E0-0x007EE250, 5.0 at 0x00B02CD0), and the setting moved
    /// by those times the step MouseZoomSensitivity x 0.05 (`CameraControllerExplore::Update` 0x007714B0, 0.05 at
    /// 0x00C0E008): a notch a tenth of z at the default 2. That move is `ApplyZoomDelta` (0x007EDBD0): it runs for a change
    /// of zero only while the scene's flag (+0x26, [`Camera::zoom_blocked`]) is up, and ends in `OnZoomChanged`
    /// ([`Camera::zoom_changed`]). A script's pending zoom goes first and the input is dropped while it lasts (0x007EEB70).
    /// Then the scene's zoom eases to the setting and the pitch follows. `scene` answers the tactical view's clearance.
    ///
    /// The update's later steps are the app's placing, in the exe's order: `UpdateFocus` (0x00771507,
    /// [`Camera::update_focus`]), `UpdateRoofFade(false)` (0x00771517, [`RoofFade::update`]) and
    /// `ReleaseBlockedTactical` (0x00771525, [`Camera::release_blocked_tactical`]); `ApplyOrbit` (0x0077150E) is run
    /// ahead of this, for the reason at [`Camera::get_orbit_place`].
    ///
    /// Left: the rig's ease of the zoom is made here, ahead of those steps, where the exe's rig eases after the whole
    /// update (`CameraRig::Update` 0x006C4C60): the focus's and the pivot's blends read the zoom one ease's step on, and a
    /// release's -1 starts easing a frame later. Left too: `UpdateUsageStats` (0x0076F750, the CALL at 0x00771534), which
    /// only counts the seconds of each view into the controller's +0x1B0..+0x1C4 for the online telemetry.
    pub fn zoom_frame(&mut self, input: ZoomInput, scene: Option<&dyn Sweeps>, dt: f32) {
        let (setting, flag, keep) = view_switch(self.zoom, self.setting, self.tactical_view);
        self.setting = setting;
        self.tactical_view = flag;
        // `SetPitchLockForView` (0x0076EA90), the switch's next step (0x0076FCB5): the table 0x00B1D928 is {0, 1}.
        self.pitch_lock = flag;
        if keep && self.pitch_kept.is_none() {
            self.pitch_kept = Some((f64::from(self.pitch) * DEGREES_PER_RADIAN) as f32);
        }
        // `UpdateFieldOfView`, the switch's last call (0x0076FCC9): it reads the eased zoom before this frame's ease.
        self.update_field_of_view();
        // `UpdatePitch` is the switch's own call (0x0076FCC2), before the base update's input: it reads the blocked flag
        // (+0x9E) as the input's `OnZoomChanged` has not yet set it this frame.
        let blocked = self.view_blocked;
        if let Some(pending) = self.zoom_pending {
            let (setting, still) = pending_zoom(self.setting, pending, dt);
            self.setting = setting;
            self.zoom_pending = still;
        } else if (input.notches != 0.0 || self.zoom_blocked) && !input.dialogue {
            let change = input.notches * input.sensitivity * ZOOM_STEP;
            self.setting += change;
            self.zoom_changed(change, scene);
        }
        let was = self.zoom;
        // `UpdateCollisionMode` (the CALL at 0x0077151E) reads the eased zoom before the rig's update eases it this frame
        // (`CameraRig::UpdateOrbit`, from `CameraRig::Update` 0x006C4C60 after the controller's).
        self.set_zoom();
        self.update_collision_mode();
        ease_zoom(&mut self.zoom, &mut self.zoom_speed, self.setting, dt);
        self.update_pitch_blocked(was, blocked, dt);
    }

    /// `CameraRig::SetZoom` (0x006C2BF0), the base update's hand-over of the setting (0x007EEB70): with the orbit's record
    /// held it is the record's wanted zoom (+0x88), which [`ease_zoom`] goes toward and here is the setting itself; with
    /// no record (the first explore update after a switch of mode, [`Camera::orbit_new`]) it is the rig's zoom (+0x24)
    /// written straight, and the orbit `ApplyOrbit` then starts takes that as its wanted zoom with its speed at 0
    /// (`StartOrbit` 0x006C4790, 0x006C4934), so nothing is eased.
    fn set_zoom(&mut self) {
        if std::mem::take(&mut self.orbit_new) {
            self.zoom = self.setting;
            self.zoom_speed = 0.0;
        }
    }

    /// The setting changed by `change`: `CameraControllerExplore::OnZoomChanged` (0x0076FAA0), then the base's (`ClampZoom`
    /// 0x007EE680).
    /// - In the tactical view, with the scene's flag up (the camera's place is in the level), the setting goes back to at
    ///   least 0.5 and the view is blocked ([`Camera::view_blocked`]), so it stays out until [`Camera::release_blocked_tactical`].
    /// - Out of it, a change toward the tactical view where [`Camera::tactical_view_clear`] fails stops the setting at 0.5
    ///   or more; a change toward the close view lifts the block.
    /// - The base clamps to [-1, 1] and clears the scene's flag.
    fn zoom_changed(&mut self, change: f32, scene: Option<&dyn Sweeps>) {
        if self.tactical_view {
            if self.zoom_blocked {
                self.setting = self.setting.max(CLOSE_VIEW_ZOOM);
                self.view_blocked = true;
            }
        } else {
            if change < 0.0 && !self.tactical_view_clear(scene, false) {
                self.setting = self.setting.max(CLOSE_VIEW_ZOOM);
            }
            if change > 0.0 {
                self.view_blocked = false;
            }
        }
        self.setting = self.setting.clamp(-1.0, 1.0);
        // `CameraControllerBase::OnZoomChanged` (0x007EE680): past the clamp, a setting at the maximum (+0x68, 1.0) or a change
        // above zero sends `TutorialControl::SendEvent(0x429, 0)` (0x007EE6E4..0x007EE733; the gates of the module and its
        // control are the host's, [`paragon_core::Functions::send_training_event`]), then +0x26 is cleared.
        if self.setting == 1.0 || change > 0.0 {
            self.zoom_event = true;
        }
        self.zoom_blocked = false;
    }

    /// The tutorial event `OnZoomChanged` is due to send (`EVENT_TYPE_TRAINING_ZOOM_IN`, 0x429 = 1065: the Fade's first training
    /// step waits for it), taken: whether it was due.
    pub fn take_zoom_event(&mut self) -> bool {
        std::mem::take(&mut self.zoom_event)
    }

    /// `CameraRig::GetOrbitPlace` (0x006C3270): the orbit's centre `pivot` (`GetOrbitCentre` 0x006C31A0) plus
    /// `FromSphericalVector` (0x004D4A10) of the rig's far offset (`OrbitFarOffset` 0x006C29D0): the far radius (+0x4C,
    /// [`FAR_RADIUS`]), the yaw (+0x18) and the far pitch (+0x50, [`Camera::far_pitch`], not the mouse's tilt).
    /// Not ported: the centre's zero vector while the rig has no orbit record (`GetOrbitCentre`'s `JZ` at 0x006C31C5), which
    /// only a zoom out in the first explore update after a switch of mode would meet, the base update's zoom (0x007EEB70)
    /// running there before `ApplyOrbit` (0x0076EFA0) starts the new orbit: the pivot here is handed in whole, and the app
    /// runs [`Camera::apply_orbit`] ahead of the frame's zoom; the sum's fourth lane (`ADDPS` 0x006C32AD), which
    /// neither `IsSphereClear` (0x006C28B0) nor `IsRayClear` (0x00648DA0) reads; and +0x18 as a yaw apart from the trail's
    /// +0x1C ([`Camera::update_orbit`] keeps the one).
    pub fn get_orbit_place(&self, pivot: Vec3) -> Vec3 {
        pivot + from_spherical(FAR_RADIUS, self.yaw, self.far_pitch)
    }

    /// `CameraControllerExplore::ApplyOrbit` (0x0076EFA0), the explore update's step after the focus: with the rig's orbit
    /// or look-at gone (`rig_orbit`, [`crate::gui::Interface::rig_orbit`]: a switch of mode cleared them), the orbit is started
    /// anew (`CameraRig::StartOrbit` 0x006C4790): the rig's far pitch (+0x50) is its pitch (+0x20, 0x006C49E5), and the
    /// record's turn and tilt lag (+0x80, +0x84) and zoom speed (+0x8C) start at 0. Then each frame `SetOrbit`
    /// (0x006C30D0) and `SetLookAt` (0x006C3130) hand the rig the pivot, the focus plus [`Camera::get_pivot_offset`], which
    /// the app's placing takes as it stands, and the rig's +0x3C is the focus's ease not running (0x0076F096), which the
    /// release reads as [`Camera::easing`] ([`Camera::pull_in`]).
    /// One flag stands for both records: outside this function they are displaced only in other modes (the dialogue's, the
    /// cutscene's, the party picker's, the fly camera's and the paperdoll's `SetPosition` 0x006C45F0, `SetOrientation`
    /// 0x006C4EC0, `StartLookAt` 0x006C4A00 and `SetCutscenePlayer` 0x006C4AF0), and the switch back clears both.
    /// The zoom at the start: the switch zeroed the rig's zoom with its records (`ClearBehaviours` 0x006C4410), the entered
    /// mode's `RetargetCamera` (0x0070BDF0) put it on the setting (`SyncZoomToScene` 0x007EE980: `SetZoom` 0x006C2BF0 with
    /// no orbit, 0x006C2C0E), and the same update's base step writes it straight again before this start, whose record
    /// takes it as its wanted zoom (+0x88, 0x006C4934). Here the zoom is put on the setting, for the view's switch that
    /// reads it first, and [`Camera::orbit_new`] has [`Camera::zoom_frame`] write the frame's setting straight. The
    /// record's pivot and radii (+0x10, +0x30, +0x40, +0x48, +0x50) and the rig's far radius (+0x4C) are the placing's own
    /// each frame ([`Camera::get_orbit_radius`]); the trail's yaw (+0x1C, 0x006C49EE) is the one [`Camera::yaw`]; the
    /// removal with no focus (0x006C47B2) is never asked, the focus (+0x70) always being passed.
    pub fn apply_orbit(&mut self, rig_orbit: &mut bool) {
        if *rig_orbit {
            return;
        }
        self.far_pitch = self.pitch;
        self.yaw_speed = 0.0;
        self.pitch_speed = 0.0;
        self.zoom = self.setting;
        self.zoom_speed = 0.0;
        self.orbit_new = true;
        *rig_orbit = true;
    }

    /// `IsTacticalViewClear` (0x0076F380) with [`Camera::get_orbit_place`] and `IsSphereClear` (0x006C28B0): the camera at
    /// the far radius about the pivot, at the yaw and the far pitch, meets nothing under 0x1024 in a sphere of 0.25 m, or of
    /// 2.5 m (`wide`, 10 times the radius) and with the ray from there to the pivot clear under 0x20 too. A level of rooms
    /// is always clear, as is a world with no scene or no focus yet.
    pub fn tactical_view_clear(&self, scene: Option<&dyn Sweeps>, wide: bool) -> bool {
        let (Some(scene), Some(focus)) = (scene, self.focus) else {
            return true;
        };
        if self.room_level {
            return true;
        }
        let pivot = focus + Vec3::new(0.0, 0.0, self.get_pivot_offset());
        let place = self.get_orbit_place(pivot);
        let radius = if wide { WIDE_SCALE * PULL_RADIUS } else { PULL_RADIUS };
        scene.sphere_clear(place, radius, PULL_MASK) && (!wide || scene.ray_clear(place, pivot, TACTICAL_RAY_MASK))
    }

    /// `ReleaseBlockedTactical` (0x0076FBC0), the explore update's last step before the rig's: a blocked tactical view lets
    /// go, and the setting goes to -1, once the wide test passes.
    pub fn release_blocked_tactical(&mut self, scene: Option<&dyn Sweeps>) {
        if self.view_blocked && self.tactical_view_clear(scene, true) {
            self.view_blocked = false;
            self.setting = -1.0;
        }
    }

    /// `GetPivotOffset` (explore 0x0076F640 over the base's 0x007EDC40): the pivot's height over the focus, the switch's ramp
    /// while it runs else the camera's, blended toward [`TACTICAL_HEIGHT`] in the band.
    ///
    /// The ramp's running byte (+0x1AC, 0x0076F657) picks its value (+0x19C) over the base's height (+0x2C, 0x007EDC4B).
    /// Under [`CLOSE_VIEW_ZOOM`] of the eased zoom (0x0076F6A3) the height is `(1 - t) x height + TACTICAL_HEIGHT x t`,
    /// `t` being `GetViewBlend(true)`, worked wide and rounded to a float once as it is stored (0x0076F6BD..0x0076F6D0);
    /// at and above it, or for a NaN zoom, the height is left as it was.
    pub fn get_pivot_offset(&self) -> f32 {
        let base = if self.height_ramp.is_some() {
            self.ramped
        } else {
            self.height
        };
        if self.zoom < CLOSE_VIEW_ZOOM {
            let t = f64::from(self.toward_tactical());
            ((1.0 - t) * f64::from(base) + f64::from(TACTICAL_HEIGHT) * t) as f32
        } else {
            base
        }
    }

    /// `CameraRig::GetOrbitRadius` (0x006C2360, the orbit's mode 0 at 0x006C2F3D): the far and close radii blended by the
    /// scene's zoom s (+0x24), (1 - s) far + s close. The orbit's mode 1 (the pitch lock, 0x006C2EB5..0x006C2F33) blends the
    /// same two: its far radius is the rig's +0x4C, which `SetOrbit` (0x006C30D0) and `StartOrbit` (0x006C4790) write with
    /// the record's +0x30.
    pub fn get_orbit_radius(&self) -> f32 {
        let s = self.scene();
        (1.0 - s) * FAR_RADIUS + CLOSE_RADIUS * s
    }

    /// `GetNormalizedZoom` (0x007EE7D0 over `NormalizeZoom` 0x007EE770 and `GetZoomRange` 0x007EE750): the setting itself, not
    /// the scene's eased zoom, from 0 tactical to 1 close.
    pub fn get_normalized_zoom(&self) -> f32 {
        (self.setting + 1.0) / 2.0
    }

    /// `UpdatePitch` (0x0076F1B0), from the close view out: at the close view the pitch is the player's. Under it, going
    /// out, the kept pitch to 45 degrees over the band. Otherwise, at the tactical view and coming back in, the kept pitch
    /// cleared and `SetPitch(45)` with the view flag's pitch lock (0x00B1D928), which makes the orbit (0x006C2C20, mode 1)
    /// blend the pitch by the scene's zoom from that 45 to the controller's +0x20, [`Camera::close_pitch`] (+0x94), which
    /// eases there toward 85, or toward 45 while the tactical view is blocked (+0x9E), over 0.1 s; that pitch is what the
    /// close view goes on from. In the band with a kept pitch the mouse's pitch lock is let go (+0x5C). `was` is the eased zoom as the controller saw it, before this frame's ease: the view flag and so the lock are from it,
    /// while the orbit blends after the ease, so the frame that crosses into the close view still blends, to 75 at s = 0.75.
    ///
    /// Not here: the close view's write of the rig's pitch limits (0x0076F1D7), which [`Camera::orbit_frame`] clamps by
    /// from [`PITCH_MIN`] and [`PITCH_MAX`] itself; the ease time's floor of 1e-6 (0x0076F2B7), under the constant 0.1
    /// that nothing writes; the 65505 that marks no kept pitch (0x0076F214), the `None` of [`Camera::pitch_kept`]; and
    /// the copies `SetPitch` and 0x0076F351 make for the orbit's behaviour, which reads the camera's own fields here.
    pub fn update_pitch(&mut self, was: f32, dt: f32) {
        self.update_pitch_blocked(was, self.view_blocked, dt);
    }

    /// [`Camera::update_pitch`] with the blocked flag (+0x9E) as `UpdateViewSwitch` (0x0076FBF0) found it, ahead of the
    /// frame's zoom input.
    fn update_pitch_blocked(&mut self, was: f32, blocked: bool, dt: f32) {
        if was >= CLOSE_VIEW_ZOOM {
            return;
        }
        match self.pitch_kept.filter(|_| was > -1.0) {
            Some(kept) => {
                self.pitch_lock = false;
                // `GetViewBlend(true)` (0x0076F22C) of the zoom before this frame's ease, which the controller reads.
                let t = get_view_blend(was);
                // 0x0076F23F to 0x0076F261: the two pitches blended in degrees, then made radians for `SetPitch`.
                self.pitch = degrees_to_radians((1.0 - t) * kept + TACTICAL_PITCH * t);
                self.far_pitch = self.pitch;
            }
            None => {
                let goal = if blocked { TACTICAL_PITCH } else { RESET_PITCH };
                let gap = (goal - self.close_pitch).abs();
                self.close_pitch = if gap >= CLOSE_PITCH_EPSILON {
                    self.close_pitch + (gap / CLOSE_PITCH_EASE * dt).min(gap) * (goal - self.close_pitch).signum()
                } else {
                    goal
                };
                self.pitch_kept = None;
                // `SetPitch(45)` itself is the rig's far pitch; the blend below is the orbit's mode 1 of it.
                self.far_pitch = degrees_to_radians(TACTICAL_PITCH);
                self.pitch = degrees_to_radians(TACTICAL_PITCH + (self.close_pitch - TACTICAL_PITCH) * self.scene());
            }
        }
    }

    /// The orbit's turn and tilt of the frame from the rates the input gave (ReadInput 0x007EDC60), through the engine's lag.
    /// The tilt is dropped while the mouse's pitch is locked ([`Camera::pitch_lock`], +0x5C). The base update hands both on negated (0x007EEB70: the scene camera's +0x44 =
    /// -yaw, +0x48 = -tilt).
    pub fn orbit_frame(&mut self, rate_x: f32, mut rate_y: f32, dt: f32) {
        if self.pitch_lock {
            rate_y = 0.0;
        }
        let turned = lag(&mut self.yaw_speed, -rate_x, dt);
        self.turned = turned;
        self.yaw += turned;
        // `CameraRig::UpdateOrbit` (0x006C2C20, 0x006C2D0C..0x006C2D63): the pitch moves by its lagged speed and is held to
        // the rig's range (+0xC to +8) in each substep, not once over the frame's whole tilt.
        let (low, high) = (degrees_to_radians(PITCH_MIN), degrees_to_radians(PITCH_MAX));
        for h in substeps(dt.min(MANAGER_STEP)) {
            self.pitch_speed += (ORBIT_GAIN * -rate_y - ORBIT_DAMP * self.pitch_speed) * h;
            self.pitch = (self.pitch + self.pitch_speed * h).clamp(low, high);
        }
    }

    /// The orbit's vertical mickeys this frame (`CameraControllerBase::ReadInput` 0x007EDC60, 0x007EDF6D-0x007EDFEA): input
    /// 12's, read only latched with the act button held (`held`), and not outside the close view (the controller's slot
    /// 0xC, `IsTacticalView`, at 0x007EDF91). Whole mickeys.
    pub fn read_input_pitch_mickeys(&self, held: bool, dy: f32) -> f32 {
        if held && !self.is_tactical_view() {
            dy.round()
        } else {
            0.0
        }
    }

    /// `CameraControllerBase::ReadInput` (0x007EDC60, 0x007EE460) puts the rig's trail back to the rigid yaw while the drag
    /// is latched (+0x10) or the controller's slot 2 (`IsTacticalCamera` 0x0076EF50, the view flag) holds.
    pub fn read_input_trail(&mut self, latched: bool) {
        if latched || self.is_tactical_view() {
            self.trail.clear();
        }
    }

    /// A and D while no drag is on and the mouse turns nothing (0x007EE26D-0x007EE3F9): the turn's rate itself, at once 0.1
    /// and growing 3 a second to 1, A's negative (the view turned left). `turning` is -1 for A, 1 for D, 0 for neither (A
    /// tested first: with both down A wins). Returns the rate when the keys turn the camera this frame. A frame the mouse
    /// turns leaves the ramp (+0x6C) as it is, latched or not: ReadInput tests the turn's rate before the latch
    /// (0x007EE279 jumps past the whole block, 0x007EE284 is under it).
    pub fn key_turn(&mut self, turning: f32, latched: bool, dialogue: bool, mouse_rate: f32, dt: f32) -> Option<f32> {
        if mouse_rate != 0.0 {
            None
        } else if latched || turning == 0.0 || dialogue {
            self.turn_ramp = 0.0;
            None
        } else {
            let ramp = (self.turn_ramp * turning + 3.0 * dt).clamp(0.1, 1.0);
            self.turn_ramp = ramp * turning;
            Some(self.turn_ramp)
        }
    }

    /// `CameraControllerBase::UpdateTargetHeight` (0x007EEA70): the pivot's height (+0x2C) eased toward the followed
    /// creature's, `tall` (its slot +0x1B0, `CCCreature::GetHeight`, asked whether it is on the follow list +0x34:
    /// [`crate::world::objects::creature_get_height`]). A gap under [`TARGET_HEIGHT_SNAP`] is closed at once (0x007EEB1A); a wider one by
    /// the gap over [`TARGET_HEIGHT_EASE_SECONDS`] times the frame, the whole gap at most (0x007EEB2C), down where the
    /// height is over the creature's (the -1.0 at 0x00AF0E48) and up otherwise.
    ///
    /// Left: the target of 0 with no creature (`FindCreature` 0x007EE810 null, the FLDZ of 0x007EEA73), since the one
    /// caller, `Update` (0x007EEB70), runs in explore and combat, where the target is the controlled creature
    /// (`RetargetCamera` 0x0070BDF0); and the ease time's floor of 1e-6 (0x007EEAE9), which the constant is over.
    pub fn update_target_height(&mut self, tall: f32, dt: f32) {
        let d = (tall - self.height).abs();
        if d < TARGET_HEIGHT_SNAP {
            self.height = tall;
            return;
        }
        let step = (d / TARGET_HEIGHT_EASE_SECONDS * dt).min(d);
        self.height += if self.height > tall { -step } else { step };
    }

    /// #34: control switched (0x00637220's FocusCameraOnObject, SetTarget; `OnTargetChanged` 0x007709B0), the view not reset
    /// behind the new creature, the old creature having been at `from` and the new at `live`. In the tactical view the pan
    /// becomes the focus less the new creature's place, so the view stays where it was (its height, [`Camera::pan_rise`],
    /// zeroed; a grab's drag kept over it); in the close view, within 15 m the
    /// pivot eases from the old creature over max(0.3, 0.6 (1 - d / 15)) s (`BeginFocusEase` 0x007707D0), beyond it cuts.
    /// The pivot's height ramps with it over the same time (`FloatRamp::Begin` 0x0045E0C0 at +0x190): from the camera's
    /// height (+0x2C), or with an ease running from the ramp's value (+0x19C), toward the camera's height as it eases (the
    /// creature's height `BeginFocusEase` gives the ramp's end, its slot +0x1B0, is overwritten by each step before use).
    /// With an ease running and the new creature beyond 15 m, the ease and its ramp stop; with none, nothing starts and
    /// nothing is written.
    /// The tactical view leaves a running ease and its ramp going (0x007709CE).
    pub fn target_switched(&mut self, from: Vec3, live: Vec3) {
        if self.is_tactical_view() {
            // The tactical branch is the pan alone (0x007709CE not taken: 0x007709D0..0x007709E7) and never begins an
            // ease; a running ease and its height ramp are not touched (+0x188, +0x190..+0x1AC). With no focus yet the
            // pan is left as it is.
            if let Some(focus) = self.focus {
                // The focus (+0x70) less the creature's place, all lanes (`SUBPS` 0x007709DD), into the pan's own lanes
                // (+0x100, 0x007709E0); its height (+0x108) then zeroed (0x007709E7). A grab's drag (+0xF0) is not
                // touched, so it stays over the new pan the grab now holds.
                let off = focus - live;
                let own = Vec2::new(off.x, off.y);
                match &mut self.grab {
                    Some((_, held)) => {
                        self.pan = own + (self.pan - *held);
                        *held = own;
                    }
                    None => self.pan = own,
                }
                self.pan_rise = 0.0;
            }
        } else {
            let running = self.easing.is_some();
            // With an ease running it starts from the eased place (+0x160), not the old creature (0x007707D0).
            let from = self.eased_at.filter(|_| running).unwrap_or(from);
            // `Vector4f::Distance` (0x004519D0, the calls at 0x00770820 and 0x00770907): x, y and z.
            let d = from.distance(live);
            if d <= FOCUS_EASE_MAX_DISTANCE {
                // Worked on the x87 stack (0x0077087F..0x00770885) and stored as a float once (0x007708A1).
                let wide = (1.0 - f64::from(d) / f64::from(FOCUS_EASE_MAX_DISTANCE)) * f64::from(FOCUS_EASE_SECONDS);
                let length = (wide as f32).max(FOCUS_EASE_MIN_SECONDS);
                self.easing = Some((from, 0.0, length));
                // `VectorEase::Start` (0x0076EE00) with a length above 0 puts the ease's place (+0x160) at its start
                // (0x0076EE34): where a further switch before the ease's first step begins from.
                self.eased_at = Some(from);
                let start = if running { self.ramped } else { self.height };
                self.height_ramp = Some((start, 0.0, length));
                self.ramped = start;
            } else if running {
                // Only a running ease is stopped, its ramp with it (+0x188, +0x1AC, 0x00770841..0x00770867); with none
                // the far creature leaves at 0x007709A1 with nothing written, a ramp still going included.
                self.easing = None;
                self.height_ramp = None;
            }
        }
        // Both branches end at the store of the new creature's place into the controller's +0x80 (0x007709FA..0x00770A01),
        // the place the first update's focus change is taken from; `SyncZoomToScene` stores it again from the controlled
        // creature when the camera is retargeted (0x0076FD9F).
        self.target_was = Some(Vec2::new(live.x, live.y));
    }

    /// `CameraControllerExplore::SnapToTarget` (0x0076FCE0): the focus (+0x70) at the followed creature's place at once
    /// (`target`, its +0x120 through `FindCreature` 0x007EE810 of the controller's +0x8), then the pan zeroed (`ClearPan`
    /// 0x0076EC00). A running ease and its height ramp go on: the snap doesn't touch them, so the next `UpdateFocus`
    /// (0x00771250, [`Camera::update_focus`]) puts the focus back on the ease's place while it runs.
    ///
    /// The viewer's point (+0xC0) then copied from the focus and the viewer registered with the current area's
    /// ChunkManager (0x0076FD0B..0x0076FD1F, `SetViewer` 0x005C97F0) keep no state of their own here: the point the
    /// module's update streams from is the focus ([`crate::game::performing::ChunkOrigin::copy_focus`]).
    ///
    /// Left: no creature found (the `JZ` at 0x0076FCEE, the focus kept). The snap is the explore mode's centring
    /// messages' (slot 0x20 from 0x0070C0E0, 0x0070C100 and 0x0070C140), sent while a controlled creature is followed,
    /// and the app's placing holds a snap until there is one.
    pub fn snap_to_target(&mut self, target: Vec3) {
        self.focus = Some(target);
        self.clear_pan();
    }

    /// The ramp's step (`StepFocusEase` 0x0076FB60): its end set to the camera's height as it is now (+0x2C into +0x194),
    /// then advanced by `SineFade::Advance` 0x005CC4D0 on the ease's sine curve. Gives the pivot's height: the ramp's value
    /// while it runs, else the camera's (`GetPivotOffset` 0x0076F640).
    pub fn step_height_ramp(&mut self, dt: f32) -> f32 {
        let Some((from, done, length)) = self.height_ramp else {
            return self.height;
        };
        let done = (done + dt).min(length);
        let s = done / length;
        self.ramped = sine_ease(from, self.height, s);
        self.height_ramp = (s < 1.0).then_some((from, done, length));
        self.ramped
    }

    /// Reset behind the creature when it is new (an area entered; `ResetBehind` 0x007EE9A0, `TurnBehind` 0x007EE880 for the
    /// yaw, `SetTarget` 0x007EE840 having told a new creature from a switch of control): the yaw behind its `facing` (radians about z), the pitch
    /// lerp(45, the close pitch, the setting's normalised zoom), no pan; the zoom kept. `tall` is the creature's height,
    /// `members` the active party with each one's selection (`CollectActivePartyMembers` 0x00770E80, [`collect_active_party_members`]).
    ///
    /// This is `CameraControllerExplore::ResetBehind` (0x00770FF0): after the yaw, the pitch and the pan it clears the
    /// pull-in (`SetCollisionMode(0, true)`, 0x00771010), and in the tactical view (+0x90 is 1) it gives the party's
    /// height (+0xE8) one step of [`RESET_HEIGHT_STEP`] with the active party, which puts it on the party's; out of the
    /// tactical view, or with no member, the height stays as it was. Its `UpdateRoofFade(true)` (0x00771019) is the
    /// host's, which has the camera's place for the test ([`RoofFade::update`] with its `reset`).
    ///
    /// Left: the mode 0 that `SetCollisionMode` stores in the rig's +0x30 (0x006C2899), [`Camera::collision_mode`]. The
    /// pull-in reads the mode only after the explore update has written its own ([`Camera::update_collision_mode`], the
    /// CALL at 0x0077151E, in [`Camera::zoom_frame`]); in the modes where the rig updates without the controller
    /// (`GameMode::UpdateCamera` 0x006942C0) Paragon runs no pull-in, and the exe's, with the pull just cleared and mode 0
    /// casting nothing, leaves the pull at 0 as well.
    pub fn target_entered(&mut self, facing: f32, tall: f32, members: &[(Vec3, bool)]) {
        self.yaw = turn_behind(Vec3::new(-facing.sin(), facing.cos(), 0.0));
        // `SetPitchFromZoom` (0x0076F550, the reset's 0x00770FFD): from the setting's normalised zoom, not the eased one.
        let s = self.get_normalized_zoom();
        // `((1 - s) x s_tacticalPitchDegrees + close x s)` times the double at 0x00AF14C0, to `CameraRig::SetPitch`.
        self.pitch = degrees_to_radians((1.0 - s) * TACTICAL_PITCH + self.close_pitch * s);
        self.far_pitch = self.pitch;
        self.clear_pan();
        self.target_was = None;
        self.focus = None;
        self.height = tall;
        // A running ease of a switch of control, and its height ramp, go on: `ResetBehind` (0x00770FF0) and `SetTarget`'s
        // `OnTargetChanged` (0x007709B0, no earlier creature: no `BeginFocusEase`) write neither +0x188 nor +0x1AC (only
        // `BeginFocusEase` 0x007707D0 clears them, for a far target).
        self.clear_pull_in();
        self.placed = None;
        // The explore reset passes a step of 65505 s to the party's height with the active party (0x00771027..0x00771041):
        // it snaps to the party's, and only in the tactical view: the view flag (+0x90) not 1 skips the call (JNZ
        // 0x00771025), the height (+0xE8) staying as it was, as it does with no members.
        if self.tactical_view {
            self.step_party_height(members, RESET_HEIGHT_STEP);
        }
    }

    /// `GameModeLoading::BeginFade` (0x006C60F0), its camera work on the explore controller (`CClientExoApp`+0x114's +0x60)
    /// once it has the controlled creature (`SetTarget` 0x007EE840 at 0x006C610B), which is at `live`, facing `facing`
    /// (radians about z) and `tall` high; `members` is the active party as [`Camera::target_entered`] takes it:
    /// - the reset byte +0x25 set (0x006C6117) and the controller's slot +0x14, `SyncZoomToScene` (0x0076FD70, the CALL at
    ///   0x006C611B): the scene's zoom put on the setting and the last target's place the creature's
    ///   ([`Camera::snap_zoom`]);
    /// - the controller's slot +0x1C, `CameraControllerExplore::Update` (0x007714B0, the CALL at 0x006C612E), given
    ///   [`FADE_STEP`]: its base update (0x007EEB70) takes the reset byte and resets the view behind the creature
    ///   (0x007EEB7C, slot +0x24, [`Camera::target_entered`]), and its `UpdateFocus` (0x00771250) steps the focus's ease
    ///   and its height ramp (`StepFocusEase` 0x0076FB60) by the whole step, which ends both: the focus is on the
    ///   creature and the pivot at the camera's height;
    /// - `CameraRig::Update` (0x006C4C60, the CALL at 0x006C613D) with the same step, whose zoom ease finds the zoom on
    ///   the setting already.
    ///
    /// Left to the first explore frame, which runs them with its own step: the update's view switch and its pitch
    /// (`UpdateViewSwitch` 0x0076FBF0 at 0x007714E9, so the close pitch eases there over its 0.1 s), the collision mode
    /// (0x0077151E) and `ReleaseBlockedTactical` (0x00771525); the roof fade's reset is the host's
    /// ([`RoofFade::update`]). Left too: the input the base update reads (`ReadInput` 0x007EDC60 at 0x007EEBBA), which under
    /// the load screen is none, and a script's pending zoom, which this step does not move (the compare with 65505 at
    /// 0x007EEC38 skips it).
    pub fn begin_fade(&mut self, facing: f32, tall: f32, members: &[(Vec3, bool)], live: Vec3) {
        self.snap_zoom();
        self.target_entered(facing, tall, members);
        self.step_ease(live, FADE_STEP);
        self.step_height_ramp(FADE_STEP);
    }

    /// `CameraRig::ClearPullIn` (0x006C2350): the pull (+0x34) and its release speed (+0x38) to 0. `SetCollisionMode` (0x006C2890) with
    /// its clear flag does it, as the loading mode's enter asks (0x006C596D).
    pub fn clear_pull_in(&mut self) {
        self.pull = 0.0;
        self.release = 0.0;
    }

    /// The party's height (`EaseTacticalHeight` 0x00770030, each frame): toward the highest member's less the margin, never
    /// under the mean, by |gap| / [`PARTY_EASE`] x dt and never past it; within [`PARTY_SNAP`] of it, put on it
    /// (0x007701C7..0x007701CB). No members leave it as it is.
    pub fn step_party_height(&mut self, members: &[(Vec3, bool)], dt: f32) {
        if let Some(goal) = party_height(members) {
            let z = self.party_z.unwrap_or(goal);
            let gap = goal - z;
            self.party_z = Some(if gap.abs() < PARTY_SNAP {
                goal
            } else {
                z + gap.signum() * (gap.abs() / PARTY_EASE * dt).min(gap.abs())
            });
        }
    }

    /// The steps of the focus's ease (`StepFocusEase` 0x00771250's call, `VectorEase::Update` 0x0076F7F0): from where the ease
    /// began to the creature at `live`, by `SineEaseVector` (0x0076EE60). The place it is at is kept as the ease's (+0x160);
    /// it is given, as the focus, only while the ease goes on.
    pub fn step_ease(&mut self, live: Vec3, dt: f32) -> Option<Vec3> {
        let eased = self.easing.map(|(from, done, length)| {
            let done = done + dt;
            let s = (done / length).min(1.0);
            self.easing = (s < 1.0).then_some((from, done, length));
            sine_ease_vector(from, live, s)
        });
        self.eased_at = eased;
        eased.filter(|_| self.easing.is_some())
    }

    /// `CameraRig::UpdateOrbit` (0x006C2C20), its place: the orbit's place about `pivot` at `radius`, from the yaw and pitch
    /// as this frame's lag left them ([`Camera::orbit_frame`]), answered (+0x80) for the pull-in to place the camera from.
    /// The record runs once in each of the frame's [`substeps`], the trail's countdown (0x006C2F46..0x006C2F73) going down by
    /// each substep. A substep the trail is on puts the yaw at the azimuth of the last place about the centre plus that
    /// substep's turn (0x006C2F78 `atan2`). In the first substep that place is the camera's as last placed, pulled in
    /// ([`Camera::placed`]): `CameraRig::Update` (0x006C4C60) copies +0x70 over +0x80 before the records run (0x006C4C96).
    /// A substep the trail is off puts it at the stored yaw plus the turn (+0x1C, 0x006C2D86). Either
    /// way the yaw is stored over +0x1C (0x006C2FEF). The centre is the same in every substep, so the frame's yaw is the
    /// trail's ([`trail_yaw`]) when the trail is on from the first substep. Once the trail comes on in a later substep, the
    /// place it swings about is one the rigid substeps already put at the stored yaw, so the frame keeps the stored yaw.
    /// The function's other parts are where the frame already has them: the lag and the pitch's range in
    /// [`Camera::orbit_frame`], the zoom's ease in [`ease_zoom`], the radius in [`Camera::get_orbit_radius`] and mode 1's
    /// pitch in [`Camera::update_pitch`].
    /// Not ported: the answer (AL = 0 at 0x006C2FF2, `CameraRig::Update` 0x006C4C60 removing a record only on true); the
    /// kept spherical parts +0x18, +0x20 and +0x28 (0x006C2D9D, 0x006C2FE5, 0x006C2FF8), which reach the place only through
    /// the y lane of mode 1's blend (0x006C2EC7), overwritten by the yaw before `FromSpherical` (0x006C2F95, 0x006C2FA7);
    /// `atan2`'s wrap of the trail's yaw into (-pi, pi] (0x006C2F88), the yaw being used only through its sine and
    /// cosine; and the zoom's snap by the rig's byte +0x3D (0x006C2E0C), which this function alone clears and no function
    /// read of the rig sets.
    pub fn update_orbit(&mut self, pivot: Vec3, radius: f32, dt: f32) -> Vec3 {
        let turned = std::mem::take(&mut self.turned);
        let mut trails = None;
        for h in substeps(dt.min(MANAGER_STEP)) {
            let on = self.trail.step(h);
            trails.get_or_insert(on);
        }
        if trails == Some(true)
            && let Some(previous) = self.placed
        {
            self.yaw = trail_yaw(previous, pivot, turned);
        }
        pivot + from_spherical(radius, self.yaw, self.pitch)
    }

    /// `CameraControllerExplore::UpdateCollisionMode` (0x0076F0B0): the rig's collision mode ([`Camera::collision_mode`],
    /// +0x30, set by `CameraRig::SetCollisionMode` 0x006C2890 without its clear, so the pull is kept) from the eased zoom
    /// (`Zoom` 0x007EE7E0) as it is when the explore update (0x007714B0) calls this, before the rig's update eases it.
    /// Not equal to the zoom's tactical end (the controller's +0x64, -1; a NaN is unequal, 0x0076F0CF): the band under
    /// [`CLOSE_VIEW_ZOOM`] (0x0076F0F3), else the close view, a NaN with it (0x0076F0FD). At the end: none in a level of
    /// rooms (+0x9D, 0x0076F0D4), else the tactical one.
    pub fn update_collision_mode(&mut self) {
        self.collision_mode = if self.zoom != -1.0 {
            if self.zoom < CLOSE_VIEW_ZOOM {
                CollisionMode::Band
            } else {
                CollisionMode::Close
            }
        } else if self.room_level {
            CollisionMode::Rooms
        } else {
            CollisionMode::Tactical
        };
    }

    /// The camera for the orbit's place `raw` about `pivot` this frame (the pull-in, #151; DAOLib dev/CAMERA.md, "Collision",
    /// and SceneCameraManager::Update 0x006C4C60): after the orbit, the camera is the orbit's place moved toward the pivot by
    /// the pull, kept from frame to frame. In the close view (the manager's mode 1) a 0.25 m capsule 0.1 m tall in z is swept
    /// from the pivot to the orbit's place under mask 0x1024 (0x006C3710 over 0x006490B0 and SweepCapsule 0x0082F600, DAOLib
    /// dev/COLLISION.md section 6), the hit nearest the sweep's start taken, as its contact plus its normal times 0.25. The
    /// start is the pivot: 0x006C3710's p0 is 0x006C2950 of the orbit behaviour, the followed creature's place plus the
    /// behaviour's offset, and its p1 the manager's +0x80, which the orbit (SceneCamera::Update 0x006C2C20) writes as that
    /// point plus the orbit's offset and from which 0x006C3010 turns the camera to look at it. Where it touches, 0x006C32C0
    /// takes want = min(|touch - place|, max(|pivot - place| - 0.25, 0)): unless the camera would move back against its look
    /// from where it was (then nothing changes), a want nearer the pivot than the pull is eased toward at 15 m/s while the ray
    /// from the eased place to the pivot is clear (0x00648DA0), and taken at once otherwise, as is a want further out; the
    /// release's speed is zeroed. Every frame after the camera is placed the release (0x006C35A0) lets the pull out by
    /// min(speed, 15) dt, held where the same capsule swept from the camera to the new place touches (mode 1 only), the speed
    /// growing by 10 a second (300 in the band, mode 2). The tactical view (mode 3) casts nothing. The manager's step is at
    /// most 0.15 s. The mode is [`Camera::collision_mode`] (the rig's +0x30), which the explore update writes
    /// ([`Camera::update_collision_mode`], 0x0076F0B0) before the rig's update eases the zoom and reads it here.
    /// The first touch along the sweep is the hit nearest its start (`World::SweepCapsuleNearest` 0x006490B0, mode 0 at
    /// 0x006C3774 and 0x006C3693: a record replaces the pick only if strictly nearer the start); what a sweep that starts in
    /// an overlap answers is the physics host's ([`Sweeps::camera_sweep`]), as is the trees' capsules (0x1000), which its scene
    /// holds. The camera's look is the way from the orbit's place to the pivot (the orientation +0x90, which `UpdateLookAt`
    /// 0x006C3010 sets as the unit way from the place +0x80 to the focus), the y axis of which `ApplyPullInHit` tests.
    pub fn pull_in(&mut self, ground: Option<&dyn Sweeps>, raw: Vec3, pivot: Vec3, dt: f32) -> Vec3 {
        let dt = dt.min(MANAGER_STEP);
        let mode = self.collision_mode;
        let close = mode == CollisionMode::Close;
        let band = mode == CollisionMode::Band;
        // `CameraRig::GetOrbitDirection` (0x006C31F0): `Vector3::Normalized` of the orbit's centre less its place, the unit x
        // at a squared length of 1e-6 or under.
        let dir = (pivot - raw).normalized();
        // The scene's mode 3 (`UpdateCollisionMode` 0x0076F0B0: the zoom all the way out in a level that is not of rooms)
        // only asks whether the camera's place is in the level (`UpdateTacticalCollision` 0x006C3180), and flags the
        // controller for the wheel (`FlagControllerBlocked` 0x006C2930); a level of rooms (mode 0) asks nothing.
        if mode == CollisionMode::Tactical
            && let Some(ground) = ground
            && !ground.sphere_clear(raw, PULL_RADIUS, PULL_MASK)
        {
            self.zoom_blocked = true;
        }
        if close
            && let Some(ground) = ground
            && let Some(touch) = ground.camera_sweep(pivot, raw, PULL_RADIUS, PULL_MASK)
        {
            self.pulled(ground, touch, raw, pivot, dir, dt);
        }
        let camera = raw + (dir * self.pull);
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
                    .camera_sweep(camera, raw + (dir * out), PULL_RADIUS, PULL_MASK)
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
    fn pulled(&mut self, ground: &dyn Sweeps, touch: Vec3, raw: Vec3, pivot: Vec3, dir: Vec3, dt: f32) {
        let want = (touch - raw)
            .length()
            .min(((pivot - raw).length() - PULL_RADIUS).max(0.0));
        if let Some(was) = self.placed {
            let moved = (raw + (dir * want)) - was;
            if moved.dot(moved) > PULL_EPSILON && moved.normalized().dot(dir) < PULL_BACK_DOT {
                return;
            }
        }
        if (want - self.pull).abs() > 1e-6 && self.pull < want {
            self.pull = (self.pull + PULL_IN * dt).min(want);
            if !ground.ray_clear(raw + (dir * self.pull), pivot, PULL_MASK) {
                self.pull = want;
            }
        } else {
            self.pull = want;
        }
        self.release = 0.0;
    }
}

/// The camera as the explore update puts it this frame, for the tactical view's tests of a pan.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The controlled creature's place (the game's).
    pub at: Vec3,
    pub height: f32,
    pub radius: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub fov: f32,
    /// The scene camera's near plane, metres: a point nearer the camera than it is not in front of it
    /// (`ICameraInternal::ProjectToScreen` 0x00465BB0's clip z at 0x00465C5A).
    pub near: f32,
    /// The client's size (`EclipseGame::GetClientRect`), pixels.
    pub size: [f32; 2],
    /// The focus's height, the party's blend included.
    pub focus_z: f32,
    /// The controlled creature's radius for `PartyInView`: its vslot 0x9C, `CCCreature::PersonalSpace` (0x006A21A0), the
    /// appearance row's PerSpace.
    pub space: f32,
}

/// Who the tactical view's tests look at.
#[derive(Clone, Debug, Default)]
pub struct Watched {
    /// The active party's places (party +0x234, `CollectActivePartyMembers` 0x00770E80), each with whether it is selected
    /// (party +0x184).
    pub members: Vec<(Vec3, bool)>,
    /// Each of `members`' radius for `PartyInView` (vslot 0x9C, `CCCreature::PersonalSpace` 0x006A21A0: PerSpace), in step.
    pub spaces: Vec<f32>,
    /// `IsHostileTargetInCentre`'s creatures: of the members' attack targets (combat data +4), those active (+0x70's slot
    /// 0x6C) and hostile to the controlled creature (`IsObjectHostile` 0x0064B900, `ForScript_IsObjectHostile` 0x0064BB40).
    pub hostile_targets: Vec<Vec3>,
}

/// `CameraControllerExplore::CollectActivePartyMembers` (0x00770E80): the active party (+0x234) in its order, each id that
/// names a creature (`GetCreatureById` 0x005D58C0, 0x00770F1C) with whether the selection (+0x184) holds it
/// (`VectorContains` 0x008663A0, 0x00770F62); none with no party (`GetParty` 0x005D57C0, 0x00770EC6). The list
/// [`Watched::members`] and [`Watched::hostile_targets`] are made of.
///
/// Left, as the game cannot reach them: the write through a null entry where `operator_new` (0x00413660) of its 8 bytes
/// fails (0x00770F37, 0x00770F40), and the default element (0x00C313C0, 0x00770F05) read for an index past the list's
/// end, which the loop's index, kept under the list's size (0x00770F78), never is.
pub fn collect_active_party_members(world: &crate::world::World) -> Vec<(u32, bool)> {
    if crate::game::party::membership::get_party(world).is_none() {
        return Vec::new();
    }
    let selection = &world.party_state.selection;
    crate::game::party::membership::members_in_order(world)
        .into_iter()
        .filter(|&m| {
            world
                .get(m)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        })
        .map(|m| (m, selection.contains(&m)))
        .collect()
}

/// `Rect::ContainsPointWithMargin` (0x0070A9B0): the point `p` is in the rect at `origin` (left +0, top +4) of `size`
/// (width +8, height +0xC) less `margin` from each end of its axis: on each, from origin + margin inclusive, up to short of
/// origin + size - margin. The exe's are ints, its sums exact: the callers give whole pixels, which keep the floats' sums as
/// exact.
pub fn contains_point_with_margin(origin: [f32; 2], size: [f32; 2], p: [f32; 2], margin: [f32; 2]) -> bool {
    origin[0] + margin[0] <= p[0]
        && p[0] < size[0] - margin[0] + origin[0]
        && origin[1] + margin[1] <= p[1]
        && p[1] < size[1] - margin[1] + origin[1]
}

/// A look-at camera's frame in the game's space: the eye and its right, up and forward (the look-at of Bevy's, up being z).
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

impl Frame {
    /// The camera at `eye` looking at `target` with z up.
    pub fn looking_at(eye: Vec3, target: Vec3) -> Self {
        let forward = legacy::normalize_or(target - eye, Vec3::new(0.0, 1.0, 0.0));
        let right = legacy::normalize_or(forward.cross(Vec3::new(0.0, 0.0, 1.0)), Vec3::new(1.0, 0.0, 0.0));
        let up = right.cross(forward);
        Self {
            eye,
            right,
            up,
            forward,
        }
    }

    /// The game's point `p` in the camera's space (x right, y up, z back: in front is negative).
    pub fn to_camera(&self, p: Vec3) -> Vec3 {
        let d = p - self.eye;
        Vec3::new(d.dot(self.right), d.dot(self.up), -d.dot(self.forward))
    }
}

impl View {
    /// The view of the camera at the focus (x, y) `focus`. The exe's tests ask the camera as it was last drawn, with the point
    /// moved instead: the same picture.
    pub fn camera(&self, focus: Vec2) -> Frame {
        let pivot = focus.extend(self.focus_z) + Vec3::new(0.0, 0.0, self.height);
        let eye = pivot + from_spherical(self.radius, self.yaw, self.pitch);
        Frame::looking_at(eye, pivot)
    }

    /// `PartyInView` (0x00770230) with the focus last at `last`: the controlled creature, or else some member, is on the
    /// screen (`ObjectScreenPosition` 0x0076EBE0, no margin). With no `trial`, as they stand. With a trial focus, on the
    /// camera moved to it, each pushed its radius and 0.5 m along the one way from the trial focus to the last.
    /// Each one's radius is its vslot 0x9C (0x00770230 calls it for the creature and for every member): `CCCreature::PersonalSpace`
    /// (0x006A21A0), the appearance row's PerSpace, from `self.space` and `spaces` (in step with `members`).
    pub fn party_in_view(&self, last: Vec2, trial: Option<Vec2>, members: &[(Vec3, bool)], spaces: &[f32]) -> bool {
        let view = self.camera(trial.unwrap_or(last));
        let push = |space: f32| {
            trial.map_or([0.0; 2], |t| {
                let way = Vec2::new(last.x - t.x, last.y - t.y);
                let l = way.length();
                if l > MIN_WAY {
                    let k = (space + MEMBER_MARGIN) / l;
                    [way.x * k, way.y * k]
                } else {
                    [0.0; 2]
                }
            })
        };
        std::iter::once((self.at, self.space))
            .chain(members.iter().zip(spaces).map(|(m, &space)| (m.0, space)))
            .any(|(m, space)| {
                let push = push(space);
                let Vec3 { x, y, z } = m;
                self.on_screen(&view, Vec3::new(x + push[0], y + push[1], z), NO_MARGIN)
            })
    }

    /// `World::IsObjectOnScreen` (0x007C4D20): the game's point `p` (the object's place with the caller's offset added) is
    /// in front of the camera `view` and its pixel inside the client less the margins, pixels
    /// (`Rect::ContainsPointWithMargin` 0x0070A9B0: from the margin, up to short of the size less it).
    /// In front is the projection's clip z at or past 0 (`ICameraInternal::ProjectToScreen` 0x00465BB0, 0x00465C5A): at
    /// least the near plane away along the view, not merely ahead of the eye. The pixel is the projection's whole one,
    /// each axis truncated toward zero (`ProjectToScreenInt` 0x00465700, `_ftol2_sse` 0x008E34F0), so a point within a
    /// pixel left of or above the client still counts.
    pub fn on_screen(&self, view: &Frame, p: Vec3, margin: [f32; 2]) -> bool {
        let Vec3 { x, y, z } = view.to_camera(p);
        if z.is_nan() || -z < self.near {
            return false;
        }
        let half = (self.fov / 2.0).tan();
        let aspect = self.size[0] / self.size[1].max(1.0);
        // x = (ndc.x * 0.5 + 0.5) * width, y = (0.5 - ndc.y * 0.5) * height (0x00465C8F-0x00465CCB).
        let (ndc_x, ndc_y) = (x / (-z * half * aspect), y / (-z * half));
        let pixel = [
            ((ndc_x * NDC_HALF + NDC_HALF) * self.size[0]).trunc(),
            ((NDC_HALF - ndc_y * NDC_HALF) * self.size[1]).trunc(),
        ];
        contains_point_with_margin([0.0; 2], self.size, pixel, margin)
    }

    /// Part of `CameraControllerExplore::KeepInView`: `KeepInView` (0x00770BB0), whether the view holds still as the creature moves by `moved` this frame (the pan taking it
    /// up), else follows. It holds where a member's attack target hostile to the creature is on the screen inside 33% of the
    /// width and height (`IsHostileTargetInCentre` 0x00770A10) and every selected member inside a quarter of the width if the
    /// creature moved along the camera's right, of the height if along its forward. Otherwise (the first test failing, or the
    /// second) it holds only where the creature is off the screen.
    /// The test of a move along an axis is the length of its projection on the axis (`Vector3::ProjectOnto` 0x0076EA20, the
    /// move's z 0) being above 0 (0x00770C7A..0x00770CBE).
    pub fn keeps_in_view(&self, focus: Vec2, moved: Vec2, watched: &Watched) -> bool {
        let view = self.camera(focus);
        let margins = |fraction: f32| [(self.size[0] * fraction).trunc(), (self.size[1] * fraction).trunc()];
        let hostile = margins(HOSTILE_MARGIN);
        if watched
            .hostile_targets
            .iter()
            .any(|t| self.on_screen(&view, *t, hostile))
        {
            let (forward, right) = (flat_forward(self.yaw), flat_right(self.yaw));
            let quarter = margins(SELECTED_MARGIN);
            let along = |axis: Vec2| moved.extend(0.0).project_onto(axis.extend(0.0)).length() > 0.0;
            let margin = [
                if along(right) { quarter[0] } else { 0.0 },
                if along(forward) { quarter[1] } else { 0.0 },
            ];
            if watched
                .members
                .iter()
                .filter(|m| m.1)
                .all(|m| self.on_screen(&view, m.0, margin))
            {
                return true;
            }
        }
        !self.on_screen(&view, self.at, [0.0; 2])
    }
}

/// The tactical view's step after the frame's pan input (`CameraControllerExplore::TacticalStep` 0x00771060), on
/// [`Camera::pan`] (the controller's offset +0x100 with the grab's +0xF0 folded in) from where the last step kept it:
/// - not while the focus's ease runs (+0x188); with the setting off the far end, a pan is given up to the ease back
///   (`EaseFocusBackToTarget` 0x0076F470): over max(0.3, 0.6 (1 - d / 60)) s from the focus to the creature, at once past
///   60 m.
/// - `PullToParty` (0x0076FDD0): with a pan, when no member is on the screen its speed grows 30 m/s² (0x00C0E038), else
///   falls 900 m/s² to nothing; while it runs the pan moves toward the member nearest the focus (chosen by x and y, the
///   way 3D: the pan's height, [`Camera::pan_rise`], moves with it). A pan under 1e-6 squared in 3D zeroes the speed.
///   The pan it tests and moves is +0x100 alone, without a grab's drag (+0xF0): the pan the grab holds while one is on.
///   Left: the w lane the `ADDPS` at 0x00770015 also adds into +0x10C, which nothing reads (the focus is x, y and z);
///   the empty element 0x00C37A84 for an index past the list's end (0x0076FE83, 0x0076FF02), the indices all being under
///   the size of a list found not empty at 0x0076FE40. A grab is ended only by `KeepInView` (0x00770BE6), in the party's
///   sight with no pan asked: out of it the grab and its anchor stay, and the next drag goes on from them.
/// - only while a member is on the screen (`PartyInView` 0x00770230): `PlayerPan` (0x007703F0) when the player pans, which
///   holds the view against the creature's move and keeps the result when the moved camera still shows a member, or drops
///   the frame's pan and starts a grab again at the cursor ([`Camera::pan_cursor`]); otherwise `KeepInView` (0x00770BB0,
///   [`View::keeps_in_view`]). Left of `PlayerPan`: the no-drag point's value (the ints at 0x00BF4D84 and 0x00BF4D88) is
///   data its code does not give, so a refused pan with no cursor (the device's -1, -1) leaves no grab here, and an
///   anchor that happened to equal the point is not told from none; the scene camera being null (0x0077044B), which
///   the area's camera never is while `TacticalStep` runs; and the w lanes (+0xFC, +0x10C) the `MOVAPS` at 0x0077072F
///   and 0x0077073B also write, which nothing reads.
///   `KeepInView` first ends a grab (0x00770BE6..0x00770C21), its drag staying in the pan. Then the pan, its height
///   counted, is no longer than the creature's flat distance from where the focus was (0x00770DDB), so a creature walking
///   toward a panned focus leaves the view where it is; a pan cut so loses its height (0x00770E52).
///   Left of `KeepInView`: the z of the drag (+0xF8) it adds to the pan's height and zeroes (0x00770BF4, 0x00770C0A),
///   a drag being the difference of two points of one horizontal plane ([`Camera::player_pan_drag`]), its z 0; the w
///   lanes (+0x10C) its `ADDPS` and `MOVAPS` also write (0x00770BF7, 0x00770DD4, 0x00770E52), which nothing reads; and
///   the empty element 0x00C37A84 for an index past the members' end (0x00770D68, 0x00770D8D), the index being under
///   the list's size (0x00770DBD).
///
///   A pan is kept only if the moved camera is also clear of the level (`PanClearsLevel` 0x0076F420, #336): the camera's
///   place (+0x70) moved by the pan's change, a 0.25 m sphere there meeting nothing under 0x1024
///   (`CameraRig::IsSphereClear` 0x006C28B0, `World::OverlapSphereNearest` 0x006493E0), unless the controller's +0x9D
///   is set, which `SyncZoomToScene` (0x0076FD70) does for a level of rooms ([`Camera::room_level`]). With no scene, or before the camera
///   was first placed, the test passes.
pub fn tactical_step(game: &mut Camera, view: &View, watched: &Watched, scene: Option<&dyn Sweeps>, dt: f32) {
    let at = view.at.xy();
    // What the player asked of the pan this frame, and the pan as the last step kept it (what the asking moved from).
    let wanted = game.pan_wanted.take();
    let arrows = std::mem::take(&mut game.pan_arrows);
    let kept = game.pan;
    if game.easing.is_some() {
        return;
    }
    let last = game.focus.map_or(at + game.pan, Vec3::xy);
    if game.setting > -1.0 {
        if game.pan.length_squared() > 0.0 {
            // The distance from the focus (+0x70) to the creature (+0x120), in 3D (0x0076F4B9: the squared lengths of all three
            // lanes, `_CIsqrt` 0x008E6240); the ease starts whenever it is within 60 m (0x0076F4E3), with or without the
            // focus having been kept: before it was, the focus is where the pan puts it.
            let focus = game.focus.unwrap_or_else(|| (at + game.pan).extend(view.focus_z));
            let d = (focus - view.at).length();
            if d <= BACK_FAR {
                let seconds = (FOCUS_EASE_SECONDS * (1.0 - d / BACK_FAR)).max(FOCUS_EASE_MIN_SECONDS);
                game.easing = Some((focus, 0.0, seconds));
                // `VectorEase::Start` (0x0076EE00) with a length above 0 puts the ease's place (+0x160) at its start
                // (0x0076EE34): where `BeginFocusEase` (0x007707D0) takes over from before the ease's first step.
                game.eased_at = Some(focus);
            }
            game.clear_pan();
        }
        return;
    }
    let visible = view.party_in_view(last, None, &watched.members, &watched.spaces);
    // The pan's own lanes (+0x100..+0x108, 0x0076FDD9..0x0076FE03), without a grab's drag (+0xF0): while a grab is on
    // that is the pan the grab holds, the drag being what `Camera::pan` has over it. Its squared length is in 3D, the
    // height with it, summed on the x87 stack and stored as a float (0x0076FE05).
    let own = game.grab.map_or(game.pan, |(_, held)| held);
    let (x, y, z) = (f64::from(own.x), f64::from(own.y), f64::from(game.pan_rise));
    if ((z * z + (x * x + y * y)) as f32) < PAN_MIN_SQ {
        game.pull_party = 0.0;
    } else if !watched.members.is_empty() {
        // `PullToParty` (0x0076FDD0): with no member to pull toward it returns before the speed is touched (0x0076FE32,
        // 0x0076FE40).
        game.pull_party = if visible {
            (game.pull_party - PARTY_PULL * PARTY_PULL * dt).max(0.0)
        } else {
            game.pull_party + PARTY_PULL * dt
        };
        // Measured from last frame's focus (+0x70); the pan takes x and y, its height the z (`ADDPS` 0x00770015).
        let focus = game.focus.unwrap_or_else(|| (at + game.pan).extend(view.focus_z));
        // The nearest member by x and y alone (0x0076FEAB: the z term is the 0 stored at 0x0076FE67), starting from member 0 at
        // 65505 (0x0076FE46) and replaced only by a strictly nearer one (0x0076FECA).
        let mut best = NEAREST_START;
        let mut nearest = &watched.members[0];
        for m in &watched.members {
            let d = m.0 - focus;
            let squared = d.x * d.x + d.y * d.y;
            if squared < best {
                best = squared;
                nearest = m;
            }
        }
        if game.pull_party > 0.0 {
            // The way is normalised in 3D (`Vector3::Normalized`, the CALL at 0x0076FFB0): (1, 0, 0) for one too short.
            let way = (nearest.0 - focus).normalized();
            let by = Vec2::new(way.x * game.pull_party * dt, way.y * game.pull_party * dt);
            game.pan += by;
            game.pan_rise += way.z * game.pull_party * dt;
            // The move is the pan's own (+0x100, 0x00770018), so a grab's held pan takes it too and its drag stays.
            if let Some(grab) = &mut game.grab {
                grab.1 += by;
            }
        }
    }
    if visible {
        let moved = game.target_was.map_or(Vec2::ZERO, |was| was - at);
        if let Some(wanted) = wanted {
            let trial = game.pan + (wanted - kept) + moved;
            // `PartyInView` first (0x00770711), then `PanClearsLevel` (0x00770721) only for a pan that shows the party: the
            // moved camera's place, where it is moved as the pan would move it.
            let shows = view.party_in_view(last, Some(at + trial), &watched.members, &watched.spaces);
            let kept_pan = shows
                && match (scene, game.placed) {
                    _ if game.room_level => true,
                    (Some(scene), Some(eye)) => scene.sphere_clear(
                        Vec3::new(eye.x + trial.x - game.pan.x, eye.y + trial.y - game.pan.y, eye.z),
                        CLEAR_RADIUS,
                        PULL_MASK,
                    ),
                    _ => true,
                };
            if kept_pan {
                game.pan = trial;
                // The pan's own lanes (+0x100, 0x0077073B) take the creature's move, and the arrows' with it
                // (0x0077052C); a drag's is the grab's (+0xF0, 0x0077072F).
                if let Some(grab) = &mut game.grab {
                    grab.1 += moved;
                    if arrows {
                        grab.1 += wanted - kept;
                    }
                }
            } else {
                // Refused (0x0077075A..0x007707B2), an arrows' pan as a drag's: the drag is folded into the pan
                // (+0x100 += +0xF0, the drag zeroed), which `Camera::pan` already holds, and the grab is anchored again
                // at the cursor as it is now.
                let cursor = game.pan_cursor;
                game.grab = (cursor != <[i32; 2]>::from(NO_CURSOR_POINT)).then_some((cursor, game.pan));
            }
        } else {
            // `KeepInView` (0x00770BB0) ends a grab: with its anchor (+0xE0, +0xE4) off the no-drag point the drag is
            // folded into the pan (+0x100 += +0xF0, 0x00770BE6..0x00770BF7), which `Camera::pan` already holds, the drag
            // zeroed and the anchor put back to the no-drag point (0x00770BFE..0x00770C21).
            game.grab = None;
            if view.keeps_in_view(last, moved, watched) {
                game.pan += moved;
            }
            // The pan's squared length in 3D, its height with it (+0x108, 0x00770E08), against the way from the creature
            // to the last focus, flat (its z the 0 at 0x00770DF0); a longer pan becomes the way, its height zeroed
            // (0x00770E4D..0x00770E52), an equal one is kept (0x00770E48).
            let to_last = last - at;
            if game.pan.length_squared() + game.pan_rise * game.pan_rise > to_last.length_squared() {
                game.pan = to_last;
                game.pan_rise = 0.0;
            }
        }
    }
}

/// The roofs' cutoff heights (metres) by the area's EnvAreaCutoffHeight, `GetRoofCutoffHeight::s_roofCutoffHeights`
/// (0x00B1D91C).
pub const ROOF_CUTOFF_HEIGHTS: [f32; 3] = [3.0, 4.0, 5.5];

/// The roofs' cutoff height (metres) where no entry of [`ROOF_CUTOFF_HEIGHTS`] is taken (0x00B1D924).
pub const ROOF_CUTOFF_DEFAULT: f32 = 5.5;

/// `CameraControllerExplore::GetRoofCutoffHeight` (0x0076FD30): in a level of rooms (the controller's +0x9D, `rooms`)
/// the entry of [`ROOF_CUTOFF_HEIGHTS`] that the current area's ChunkManager's +0x78 names (`cutoff_height`, what
/// [`area_layout_load_cutoff_height`](crate::world::rooms::area_layout_load_cutoff_height) leaves there), compared
/// unsigned (`JA` at 0x0076FD52), so a value past 2 takes no entry; else [`ROOF_CUTOFF_DEFAULT`].
///
/// Left: the null ChunkManager (`Camera::GetCurrentAreaChunkManager` 0x0076F720, the `JZ` at 0x0076FD4A). The one
/// caller, `SyncZoomToScene` (0x0076FD70), sets +0x9D from `IsCurrentAreaRoomLevel` (0x0067B860) just before the call,
/// which answers true only through the area's ChunkManager, so a level of rooms always has one; with no area the level
/// is not of rooms and the height is the default by the first test.
pub fn get_roof_cutoff_height(rooms: bool, cutoff_height: u32) -> f32 {
    usize::try_from(cutoff_height)
        .ok()
        .filter(|_| rooms)
        .and_then(|h| ROOF_CUTOFF_HEIGHTS.get(h))
        .copied()
        .unwrap_or(ROOF_CUTOFF_DEFAULT)
}

/// The game-mode controller's roof fade (+0xB0) and the controller's state of it (+0x9C), and the value last given the
/// cut-away meshes.
#[derive(Clone, Debug)]
pub struct RoofFade {
    pub above: bool,
    pub value: f32,
    from: f32,
    to: f32,
    length: f32,
    time: f32,
    /// The value kept while a conversation or a cutscene shows the roofs (+0xC0), given back as it ends
    /// ([`RoofFade::show_roofs_for_scene`]).
    saved: f32,
    /// Whether the last frame was in a conversation or a cutscene, and a view's reset asked since the explore controller
    /// last ran ([`RoofFade::update`]).
    in_scene: bool,
    reset_due: bool,
    pub shown: f32,
}

impl Default for RoofFade {
    fn default() -> Self {
        Self {
            above: false,
            value: 1.0,
            from: 1.0,
            to: 1.0,
            length: 0.0,
            time: 0.0,
            saved: 1.0,
            in_scene: false,
            reset_due: false,
            shown: 1.0,
        }
    }
}

impl RoofFade {
    /// The fade let go (another camera shows), keeping the value last given the meshes.
    pub fn released(shown: f32) -> Self {
        Self {
            shown,
            ..Self::default()
        }
    }

    /// `GameModeController::SetRoofFade` (0x00640250): from the value now toward 0 (`above`) or 1 over `length`, the
    /// elapsed time 0. A length above 0 leaves the value where it is and runs the fade; one of 0 or under lands on the
    /// end at once and runs nothing (0x006402A4-0x006402D1).
    ///
    /// Left: a NaN length, which the exe's `TEST AH,0x5` / `JP` at 0x006402A4 sends the way of 0. Its one caller
    /// (`UpdateRoofFade`, 0x0076F5A0) passes only 0 or the 0.2 s at 0x00C0E040 ([`ROOF_FADE`]). Left too: the
    /// immediate flag at +0xD4 (0x006402C2, 0x006402DB), which only makes `SetCutoff` (0x004670C0) push an unchanged
    /// value to the cut-away meshes again; and the running byte +0xCC (0x006402BB, 0x006402CB), which [`Self::step`]
    /// reads off `length` and `time` instead.
    pub fn start(&mut self, above: bool, length: f32) {
        self.from = self.value;
        self.to = if above { 0.0 } else { 1.0 };
        self.length = length;
        self.time = 0.0;
        if length <= 0.0 {
            self.value = self.to;
        }
    }

    /// `GameModeController::ShowRoofsForScene` (0x006403F0), the roofs' side: as a conversation or a cutscene begins
    /// (`GameModeDialog::BeginConversation` 0x006913E0, `GameModeCutscene::Enter` 0x00692980: `restore` false) the value
    /// is kept (+0xC0) and the roofs shown at once (1); as it ends (`GameModeDialog::Leave` 0x006910D0,
    /// `GameModeCutscene::Leave` 0x00692450: `restore` true) the kept value is given back at once. Either way the fade
    /// runs from the value it had (+0xB0) to the new one (+0xB4) over no time (+0xB8 and +0xC4 0), stopped (+0xCC clear),
    /// so a fade under way is dropped; the controller's own answer (`above`, its +0x9C) is left as it is.
    pub fn show_roofs_for_scene(&mut self, restore: bool) {
        let to = if restore {
            self.saved
        } else {
            self.saved = self.value;
            1.0
        };
        self.from = self.value;
        self.to = to;
        self.length = 0.0;
        self.time = 0.0;
        self.value = to;
    }

    /// The frame's fade, by the game's mode. `ShowRoofsForScene` (0x006403F0) is called as a conversation or a cutscene
    /// begins and as it ends, which the host sees as `scene_on` changing ([`Self::show_roofs_for_scene`]). While the scene
    /// lasts the explore controller's test is not made: `UpdateRoofFade` (0x0076F5A0) is `CameraControllerExplore::Update`'s
    /// (0x007714B0) and the reset's, and the dialog and cutscene modes' `UpdateCamera` is the base mode's (0x006942C0), the
    /// rig's update with no controller's; so the value stays the one the scene set. Out of a scene the test is followed
    /// ([`Self::follow`]: `above`, and `reset` for a view reset behind the leader). A reset asked while the scene lasts
    /// reaches the fade at the controller's next update, as the one `GameModeCutscene::Leave` (0x00692450) asks for before
    /// its `ShowRoofsForScene(true)` does.
    pub fn update(&mut self, scene_on: bool, above: bool, reset: bool, dt: f32) {
        if std::mem::replace(&mut self.in_scene, scene_on) != scene_on {
            self.show_roofs_for_scene(!scene_on);
        }
        self.reset_due |= reset;
        if !scene_on {
            let reset = std::mem::take(&mut self.reset_due);
            self.follow(above, reset, dt);
        }
    }

    /// 0x005CC4D0: the step, eased by 0x005CBC90.
    pub fn step(&mut self, dt: f32) {
        if self.length > 0.0 && self.time < self.length {
            self.time = (self.time + dt).min(self.length);
            let t = self.time / self.length;
            self.value = sine_ease(self.from, self.to, t);
        }
    }

    /// 0x0076F5A0: the fade started as the cutoff test's answer (`above`: the camera higher over the focus than the cutoff's
    /// height) changes, at once on a `reset`, then stepped.
    pub fn follow(&mut self, above: bool, reset: bool, dt: f32) {
        if above && (!self.above || reset) {
            self.start(true, if reset { 0.0 } else { ROOF_FADE });
            self.above = true;
        } else if !above && (self.above || reset) {
            self.start(false, if reset { 0.0 } else { ROOF_FADE });
            self.above = false;
        }
        self.step(dt);
    }
}

/// `GraphicsStructures::Object::SetEnvModelCutAwayOverride` 0x00546650 (Object slot 0x148), which a room's model
/// creation (0x0053A510, at 0x0053A737..0x0053A755) calls with false for an EnvModelCutAwayOverride of 1 and true for 2,
/// and not at all for any other. Every node of the Object (its list, +0x5C..+0x60) whose kind (the node's slot 0x1C) is
/// 1, a mesh, has its cut-away byte (+0x1C9, the one the area's cutoff tests, 0x00466F40) set to `over`, whatever the
/// mesh's own MMHMeshCutAway was; a node of any other kind is left as it is. Then the Object's flag bit 8 (+0x258) is set
/// for true and cleared for false (0x005466D9..0x005466EB), the bit by which the cutoff writes the Object's emitters'
/// opacity. `meshes` is the Object's nodes in order, each mesh node's cut-away byte and `None` for a node that is not a
/// mesh; `emitters_cut_away` is the flag's bit.
pub fn set_env_model_cut_away_override(over: bool, meshes: &mut [Option<bool>], emitters_cut_away: &mut bool) {
    for cut_away in meshes.iter_mut().flatten() {
        *cut_away = over;
    }
    *emitters_cut_away = over;
}

/// The part of `CClientExoApp::FrameUpdate` (0x005D7560) at 0x005D7729 to 0x005D776A: the float the frame gives the scene
/// camera after its place, field of view and shake offset (its slot 0x24, `SceneCamera::SetFloat138` 0x005377D0, which
/// passes it to the render camera's slot 0x24, `ICameraInternal::SetFloat138` 0x00465690: the camera's +0x138). In a
/// cutscene or a conversation (`GetGameMode` 0x005D5E70 answering 5 or 4) it is 0. In any other mode, while the rig holds
/// an orbit (`CameraRig::HasOrbit` 0x006C3260), it is 1 less the rig's eased zoom (+0x24, 0 tactical to 1 close:
/// [`Camera::scene`]), which is `orbit_zoom` here. With no orbit the camera is given nothing (`None`) and keeps the float it
/// has. `ShadowMaps::UpdateSplits` (0x00453740) reads it back and moves the sun's maps out as the view zooms out
/// (`shadow_maps::update_splits_widened`).
pub fn frame_update_split_blend(mode: crate::gui::GameMode, orbit_zoom: Option<f32>) -> Option<f32> {
    if matches!(mode, crate::gui::GameMode::Cutscene | crate::gui::GameMode::Dialog) {
        return Some(0.0);
    }
    orbit_zoom.map(|zoom| 1.0 - zoom)
}

/// The camera rig's shake (`CameraRigShake`, the rig's +0x114): started by a temporary camera shake effect
/// (`EffectsManager::ApplyCameraShake` 0x0079F300 -> `Camera::StartShake` 0x0079D4D0 -> `CameraRig::StartShake` 0x006C2390), advanced
/// each frame (`CameraRigShake::Update` 0x006C2440) and read as an offset (`CameraRig::GetShakeOffset` 0x006C23E0, +0x20), which
/// `CClientExoApp::FrameUpdate` (0x005D7560) hands the scene camera (its slot 0x10; what that does with it is unread).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraShake {
    /// The effect's four floats: the frequencies (x, y) then the amplitudes (x, y).
    frequency: [f32; 2],
    amplitude: [f32; 2],
    /// Seconds into the shake, and its length.
    time: f32,
    duration: f32,
    /// The offset of this frame (z is always 0).
    offset: Vec3,
}

impl CameraShake {
    /// `CameraRig::StartShake`: refused (false) while a shake is still running; otherwise it replaces the last one from time 0.
    pub fn start(&mut self, frequency: [f32; 2], amplitude: [f32; 2], seconds: f32) -> bool {
        if self.time < self.duration {
            return false;
        }
        *self = Self {
            frequency,
            amplitude,
            time: 0.0,
            duration: seconds,
            offset: self.offset,
        };
        true
    }

    /// `CCObject::ApplyCameraShake` (0x00695FE0), the holder's slot 0x48 that `EffectsManager::ApplyCameraShake` (0x0079F300)
    /// calls for a temporary shake: the effect's length (+0x2C, read at 0x00695FE9, its milliseconds over 1000 as
    /// `VfxManager::StartCameraShake` 0x0079D4E8 divides them, which [`EffectData::duration`] holds as seconds) and its own
    /// floats 0 to 3 (`CDataArrays::GetFloat` 0x00A5A250 on the effect itself, 0x00695FEE..0x00696017; 0.0 for one the list
    /// has not, the `FLDZ` at 0x00A5A279) handed in that order to `CameraRig::StartShake` (0x006C2390): the frequencies x and
    /// y, then the amplitudes. Whether the rig took it ([`CameraShake::start`]).
    ///
    /// [`EffectData::duration`]: crate::game::effects::EffectData::duration
    pub fn apply_camera_shake(&mut self, effect: &crate::game::effects::EffectData) -> bool {
        let float = |i: usize| effect.floats.get(i).copied().unwrap_or(0.0);
        self.start([float(0), float(1)], [float(2), float(3)], effect.duration)
    }

    /// Whether a shake is running.
    pub fn running(&self) -> bool {
        self.time < self.duration
    }

    /// `CameraRigShake::Update` (0x006C2440): while the time is short of the length, the offset is `sin(f_x p) a_x (1 - p)` and
    /// `cos(f_y p) a_y (1 - p)` for the progress `p`, so it dies away; at the end the time is set to the length and the offset
    /// to zero. After the end nothing changes. It is given the frame's time as `CameraRig::Update` (0x006C4C60) does, at most the
    /// manager's step (0x006C4C82: the cap that update takes at its start, 0x00C038F4; the shake is stepped last, 0x006C4E90), so a long frame does not run it faster.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.min(MANAGER_STEP);
        if !self.running() {
            return;
        }
        let p = self.time / self.duration;
        if p >= 1.0 {
            self.time = self.duration;
            self.offset = Vec3::ZERO;
            return;
        }
        let fade = 1.0 - p;
        self.offset = Vec3::new(
            (self.frequency[0] * p).sin() * (self.amplitude[0] * fade),
            (self.frequency[1] * p).cos() * (self.amplitude[1] * fade),
            0.0,
        );
        self.time += dt;
    }

    /// The offset `update` last made.
    pub fn offset(&self) -> Vec3 {
        self.offset
    }

    /// The turn the shake gives the view, (yaw, pitch) in degrees: `CClientExoApp::FrameUpdate` (0x005D7560) builds
    /// `Quaternion::FromYawPitchRoll(SHAKE_DEGREES x offset.x, SHAKE_DEGREES x offset.y, 0)` (0x004EE200, degrees scaled by
    /// 0.0174533), turned about the rig's own up (yaw) and right (pitch) axes, and multiplies it onto the rig's orientation
    /// (`orientation x shake x FromYawPitchRoll(0, 90, 0)`, the last a fixed change of the scene camera's frame) every frame, in
    /// every mode.
    pub fn view_turn(&self) -> (f32, f32) {
        (SHAKE_DEGREES * self.offset.x, SHAKE_DEGREES * self.offset.y)
    }
}

/// How far from 1 the pixel-aspect ratio must be to be kept: the double 0.05 at 0x00AF70B0, which `UpdateAspectCorrection`
/// compares the float distance against unrounded (0x0086A6DB); 0.05 as a float is a hair above it.
pub const PIXEL_ASPECT_BAND: f64 = 0.05;

/// `UpdateAspectCorrection` (0x0086A500): the factor for the primary display's registry mode of `display` pixels (w, h)
/// under a back buffer of `back`. 1.0 windowed, with `DisableAspectRatioCorrection` set, or when the ratio's distance from
/// 1 is at most [`PIXEL_ASPECT_BAND`] (kept only when strictly over it, a NaN not). Else (display w / back w) / (display
/// h / back h). A display of no mode (0 pixels, `EnumDisplaySettingsW` failing or lacking its sizes) gives 1.0.
///
/// Not ported: the inverted quotient at 0x0086A5C0. With `DM_DISPLAYORIENTATION` set the exe reads the word at the
/// `DEVMODEW`'s +0x4C (0x0086A5B0), which for a display is the low half of `dmPosition.x`, not `dmDisplayOrientation`
/// (+0x54), and inverts when it is neither 0 nor 2. The mode asked for is the primary display's (a null device name,
/// 0x0086A561), whose desktop position is always (0, 0): the word is 0 and the branch is never taken, however the display
/// is turned.
#[cfg_attr(not(test), allow(dead_code))] // for a stretched fullscreen mode, which Paragon does not offer
pub fn pixel_aspect(display: (u32, u32), back: (u32, u32), fullscreen: bool, disabled: bool) -> f32 {
    if !fullscreen || disabled || display.0 == 0 || display.1 == 0 || back.0 == 0 || back.1 == 0 {
        return 1.0;
    }
    let ratio = (display.0 as f32 / back.0 as f32) / (display.1 as f32 / back.1 as f32);
    if f64::from((1.0 - ratio).abs()) > PIXEL_ASPECT_BAND {
        ratio
    } else {
        1.0
    }
}

/// A plane distance as the camera takes it: a zero is 0.1 (0x00A2635B-0x00A26395).
pub fn plane(d: f32) -> f32 {
    if d == 0.0 { 0.1 } else { d }
}

#[cfg(test)]
mod tests {
    /// `Object::SetEnvModelCutAwayOverride` (0x00546650) with true writes true into every mesh node's cut-away byte
    /// (0x005466CC), the ones that were false and the ones already true.
    #[test]
    fn a_true_override_cuts_every_mesh_away_whatever_it_was() {
        let mut meshes = [Some(false), Some(true), Some(false)];
        let mut flag = false;
        set_env_model_cut_away_override(true, &mut meshes, &mut flag);
        assert_eq!(meshes, [Some(true), Some(true), Some(true)]);
    }

    /// With false it writes false into every mesh node's byte (0x005466CC), a mesh marked MMHMeshCutAway among them.
    #[test]
    fn a_false_override_leaves_no_mesh_cut_away_whatever_it_was() {
        let mut meshes = [Some(true), Some(false), Some(true)];
        let mut flag = true;
        set_env_model_cut_away_override(false, &mut meshes, &mut flag);
        assert_eq!(meshes, [Some(false), Some(false), Some(false)]);
    }

    /// A node whose kind is not 1 is passed over (0x0054669E), for either value, and the mesh nodes about it are
    /// still written.
    #[test]
    fn a_node_that_is_not_a_mesh_is_left_as_it_is() {
        for over in [true, false] {
            let mut nodes = [None, Some(!over), None, Some(over), None];
            let mut flag = false;
            set_env_model_cut_away_override(over, &mut nodes, &mut flag);
            assert_eq!(nodes, [None, Some(over), None, Some(over), None]);
        }
    }

    /// The Object's flag bit 8 is set for true (0x005466DD) and cleared for false (0x005466EB), whatever it was.
    #[test]
    fn the_objects_flag_bit_8_follows_the_override_whatever_it_was() {
        for before in [false, true] {
            let mut meshes = [Some(false)];
            let mut flag = before;
            set_env_model_cut_away_override(true, &mut meshes, &mut flag);
            assert!(flag);
            let mut flag = before;
            set_env_model_cut_away_override(false, &mut meshes, &mut flag);
            assert!(!flag);
        }
    }

    /// An Object with no nodes skips the loop (0x00546671) and still has its flag written.
    #[test]
    fn an_object_with_no_nodes_still_takes_the_flag() {
        let mut flag = false;
        set_env_model_cut_away_override(true, &mut [], &mut flag);
        assert!(flag);
        set_env_model_cut_away_override(false, &mut [], &mut flag);
        assert!(!flag);
    }

    /// Fixture: a pull-in in progress.
    const FIXTURE_PULL: f32 = 0.4;
    /// Fixture: a release speed in progress.
    const FIXTURE_RELEASE: f32 = 3.0;

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// A radius, a yaw and a pitch the compiler cannot fold, so both sides of an exact comparison take their sines and
    /// cosines at run time.
    fn opaque(radius: f32, yaw: f32, pitch: f32) -> (f32, f32, f32) {
        std::hint::black_box((radius, yaw, pitch))
    }

    /// `Vector3::FromSpherical` (0x004D4990): x is the radius times cos(yaw) (0x004D49E9), then times sin(pitch)
    /// (0x004D49F1), to the bit.
    #[test]
    fn from_spherical_x_is_r_cos_yaw_then_sin_pitch() {
        for (r, yaw, pitch) in [(3.0, 0.4, 1.1), (7.3, 2.9, 0.37), (11.7, -1.3, 2.2), (0.83, 5.1, 1.9)] {
            let (r, yaw, pitch) = opaque(r, yaw, pitch);
            let x = super::from_spherical(r, yaw, pitch).x;
            assert_eq!(x, r * yaw.cos() * pitch.sin(), "{r} {yaw} {pitch}");
        }
    }

    /// `Vector3::FromSpherical` (0x004D4990): y is sin(yaw) times the radius (0x004D49FB), then times sin(pitch)
    /// (0x004D49FD), to the bit.
    #[test]
    fn from_spherical_y_is_sin_yaw_r_then_sin_pitch() {
        for (r, yaw, pitch) in [(3.0, 0.4, 1.1), (7.3, 2.9, 0.37), (11.7, -1.3, 2.2), (0.83, 5.1, 1.9)] {
            let (r, yaw, pitch) = opaque(r, yaw, pitch);
            let y = super::from_spherical(r, yaw, pitch).y;
            assert_eq!(y, yaw.sin() * r * pitch.sin(), "{r} {yaw} {pitch}");
        }
    }

    /// `Vector3::FromSpherical` (0x004D4990): z is the radius times cos(pitch) (0x004D4A04), the same at every yaw.
    #[test]
    fn from_spherical_z_is_r_cos_pitch_whatever_the_yaw() {
        for yaw in [0.0, 1.0, 2.5, -2.0] {
            let (r, yaw, pitch) = opaque(2.0, yaw, 0.7);
            let z = super::from_spherical(r, yaw, pitch).z;
            assert_eq!(z, r * pitch.cos(), "yaw {yaw}");
        }
    }

    /// `Vector3::FromSpherical` (0x004D4990): the pitch is from straight above, the yaw from +x toward +y.
    #[test]
    fn from_spherical_pitch_is_from_above_and_yaw_from_x_toward_y() {
        use std::f32::consts::{FRAC_PI_2, PI};
        for yaw in [0.0, 1.0, 2.5, -3.0] {
            let at = super::from_spherical(5.0, yaw, 0.0);
            assert!(near(at, Vec3::new(0.0, 0.0, 5.0)), "yaw {yaw}: {at:?}");
        }
        assert!(near(
            super::from_spherical(5.0, 0.0, FRAC_PI_2),
            Vec3::new(5.0, 0.0, 0.0)
        ));
        assert!(near(
            super::from_spherical(5.0, FRAC_PI_2, FRAC_PI_2),
            Vec3::new(0.0, 5.0, 0.0)
        ));
        assert!(near(
            super::from_spherical(5.0, PI, FRAC_PI_2),
            Vec3::new(-5.0, 0.0, 0.0)
        ));
        assert!(near(super::from_spherical(5.0, 0.0, PI), Vec3::new(0.0, 0.0, -5.0)));
    }

    /// `Vector3::FromSpherical` (0x004D4990): the point scales with the radius (loaded once at 0x004D49E0 for all three
    /// products): none gives the origin, a negative one the point mirrored through it, and the length is the radius.
    #[test]
    fn from_spherical_scales_with_the_radius() {
        let (yaw, pitch) = (0.9, 0.6);
        assert_eq!(super::from_spherical(0.0, yaw, pitch), Vec3::ZERO);
        let one = super::from_spherical(1.0, yaw, pitch);
        assert!((one.length() - 1.0).abs() < 1e-5, "{one:?}");
        assert!(near(super::from_spherical(4.0, yaw, pitch), one * 4.0));
        assert!(near(super::from_spherical(-2.0, yaw, pitch), one * -2.0));
        assert!((super::from_spherical(4.0, yaw, pitch).length() - 4.0).abs() < 1e-5);
    }

    /// `View::camera` puts the eye at the pivot plus `FromSpherical` (0x004D4990) of its radius, yaw and pitch: the eye is
    /// the camera's own origin, and the pivot is straight ahead of it, the radius away.
    #[test]
    fn the_views_eye_is_the_pivot_plus_from_spherical() {
        let view = super::View {
            at: Vec3::ZERO,
            height: 1.5,
            radius: 6.0,
            pitch: 1.0,
            yaw: 0.5,
            fov: 1.0,
            near: 0.1,
            size: [800.0, 600.0],
            focus_z: 2.0,
            space: 0.5,
        };
        let place = super::from_spherical(6.0, 0.5, 1.0);
        let eye = Vec3::new(3.0 + place.x, -1.0 + place.y, 3.5 + place.z);
        let frame = view.camera(Vec2::new(3.0, -1.0));
        assert!(near(frame.to_camera(eye), Vec3::ZERO), "{:?}", frame.to_camera(eye));
        assert!(near(
            frame.to_camera(Vec3::new(3.0, -1.0, 3.5)),
            Vec3::new(0.0, 0.0, -6.0)
        ));
    }

    /// `CameraRig::ClearPullIn` (0x006C2350) zeroes the pull and its release speed.
    #[test]
    fn clear_pull_in_zeroes_the_pull_and_the_release() {
        let mut c = Camera {
            pull: FIXTURE_PULL,
            release: FIXTURE_RELEASE,
            ..Camera::default()
        };
        c.clear_pull_in();
        assert_eq!((c.pull, c.release), (0.0, 0.0));
    }

    /// `CameraRig::ClearPullIn` (0x006C2350) writes only +0x34 and +0x38: the rest of the camera stands as it was.
    #[test]
    fn clear_pull_in_leaves_the_rest_of_the_camera() {
        let mut c = Camera {
            pull: FIXTURE_PULL,
            release: FIXTURE_RELEASE,
            yaw: 1.25,
            pitch: 0.5,
            ..Camera::default()
        };
        let mut expected = c.clone();
        expected.pull = 0.0;
        expected.release = 0.0;
        c.clear_pull_in();
        assert_eq!(format!("{c:?}"), format!("{expected:?}"));
    }

    /// Fixture: a party member's PerSpace.
    const MEMBER_SPACE: f32 = 0.35;
    /// Fixture: a focus 60 m off the screen.
    const OFF_SCREEN: Vec2 = Vec2::new(0.0, 60.0);
    /// Fixture: a pan that a focus ease starts from, within the 60 m cut.
    const NEAR_FOCUS: f32 = 30.0;
    /// Fixture: a pan, and a height of the focus, past the 60 m cut.
    const PAST_CUT: f32 = 70.0;
    /// Fixture: a height of the focus within the cut, over a pan of one metre.
    const FOCUS_UP: f32 = 10.0;
    /// Fixture: a setting toward the close view (past the tactical one).
    const SETTING_CLOSER: f32 = 0.5;
    /// Fixture: the least length of an ease, seconds (`EaseFocusBackToTarget`'s floor, 0x00C0E048).
    const EASE_LEAST: f32 = 0.3;
    /// Fixture: the length of an ease of a focus `FOCUS_UP` away: 0.6 (1 - 10 / 60).
    const EASE_FROM_UP: f32 = 0.5;
    /// Fixture: a pan the camera holds.
    const PAN_HELD: Vec2 = Vec2::new(3.0, 4.0);
    /// Fixture: a pan the player asked for.
    const PAN_ASKED: Vec2 = Vec2::new(5.0, 6.0);
    /// Fixture: the pixel a grab began at.
    const GRAB_PIXEL: [i32; 2] = [10, 20];
    /// Fixture: a member for the pull (the focus is `OFF_SCREEN`, the creature at the origin): 3 m off the focus's x, 55 m
    /// from it in y and 90 m below it.
    const MEMBER_BELOW: (Vec3, bool) = (Vec3::new(3.0, 5.0, -90.0), true);
    /// Fixture: a member 65 m from the focus and 5 m up.
    const MEMBER_UP: (Vec3, bool) = (Vec3::new(0.0, -5.0, 5.0), true);
    /// Fixture: a member 400 m off in x.
    const MEMBER_FAR_X: (Vec3, bool) = (Vec3::new(400.0, 0.0, 0.0), true);
    /// Fixture: a member 300 m off in -y.
    const MEMBER_FAR_Y: (Vec3, bool) = (Vec3::new(0.0, -300.0, 0.0), true);
    /// Fixture: a pull speed given to the step.
    const SPEED_HELD: f32 = 7.0;
    /// Fixture: a frame of 30 Hz.
    const FRAME: f32 = 1.0 / 30.0;
    /// Fixture: the tolerance of an ease's length.
    const EPSILON: f32 = 1e-5;
    use super::*;
    use std::f32::consts::PI;

    /// `EclipseGame::CreateScene` (0x0040AE60) gives a new area scene's camera a near plane of 0.15 (the float at
    /// 0x00ADEEA8, handed to `SetNearFar` at 0x0040AF82).
    #[test]
    fn the_area_cameras_near_plane_is_0_15() {
        assert_eq!(AREA_NEAR, 0.15);
    }

    /// `GetRoofCutoffHeight` 0x0076FD30 (0x0076FD54): in a level of rooms EnvAreaCutoffHeight 0, 1 and 2 take the
    /// table's 3, 4 and 5.5 m.
    #[test]
    fn a_level_of_rooms_takes_the_height_its_cutoff_height_names() {
        assert_eq!(get_roof_cutoff_height(true, 0), 3.0);
        assert_eq!(get_roof_cutoff_height(true, 1), 4.0);
        assert_eq!(get_roof_cutoff_height(true, 2), 5.5);
    }

    /// +0x9D clear (the `JZ` at 0x0076FD41): a level not of rooms has the default whatever its cutoff height says.
    #[test]
    fn a_level_not_of_rooms_has_the_default_height() {
        for h in [0, 1, 2, 7] {
            assert_eq!(get_roof_cutoff_height(false, h), ROOF_CUTOFF_DEFAULT);
        }
        assert_eq!(get_roof_cutoff_height(false, 0), 5.5);
    }

    /// The index is compared unsigned (`JA` at 0x0076FD52): past 2 takes no entry, a negative dword (bits read as u32)
    /// as well.
    #[test]
    fn a_cutoff_height_past_the_table_has_the_default_height() {
        assert_eq!(get_roof_cutoff_height(true, 3), ROOF_CUTOFF_DEFAULT);
        assert_eq!(get_roof_cutoff_height(true, u32::MAX), ROOF_CUTOFF_DEFAULT);
    }

    /// `CameraRig::UpdateOrbit`'s trail (0x006C2F2E): armed by a click's walk, 0.5 s on it turns on, and while it is on the camera
    /// stays where it was while the creature walks away, so the yaw swings round to behind the walk; a clear (the orbit, a key)
    /// puts it back to the rigid yaw.
    #[test]
    fn the_camera_trails_a_creature_half_a_second_after_a_click_walk_begins() {
        let mut trail = Trail::default();
        assert!(!trail.step(0.1), "nothing armed: no countdown, no trail");
        trail.arm();
        assert_eq!(trail.wait, 0.5);
        assert!(!trail.step(0.25) && !trail.step(0.25), "0.5 - 0.5 is not below 0");
        assert!(trail.step(0.01), "past it the trail is on");
        assert!(trail.step(0.01) && trail.following, "and stays on");
        trail.arm();
        assert!(trail.wait < 0.0, "an armed trail is not armed again");
        trail.clear();
        assert!(!trail.step(0.1));
        assert_eq!(trail, Trail::default());
        // The countdown starts only from clear.
        trail.arm();
        trail.arm();
        assert_eq!(trail.wait, Trail::WAIT);
    }

    /// `CCCreature::UpdateMovement` (0x006BB9ED..0x006BBA1D): the countdown starts at 0.5 s (0x00B0F28C) only with the rig's
    /// byte off and its float negative; a countdown running (0 or more) or a trail on is left as it is.
    #[test]
    fn update_movement_arms_the_trail_only_when_off_with_no_countdown() {
        let mut trail = Trail {
            following: false,
            wait: -0.01,
        };
        trail.arm();
        assert_eq!(trail.wait, Trail::WAIT);
        for wait in [0.0, 0.2] {
            let mut trail = Trail { following: false, wait };
            trail.arm();
            assert_eq!(trail.wait, wait);
        }
        let mut trail = Trail {
            following: true,
            wait: -1.0,
        };
        trail.arm();
        assert_eq!(
            trail,
            Trail {
                following: true,
                wait: -1.0
            }
        );
    }

    /// `CCCreature::UpdateMovement` (0x006BBB49..0x006BBB52): the controller answering false clears the trail, the byte 0 and the
    /// float -1.0 (0x00AE2E00), from any state.
    #[test]
    fn update_movement_clears_the_trail_to_off_and_minus_one() {
        for (following, wait) in [(true, -1.0), (false, 0.3), (true, 0.2)] {
            let mut trail = Trail { following, wait };
            trail.clear();
            assert_eq!(
                trail,
                Trail {
                    following: false,
                    wait: -1.0
                }
            );
        }
    }

    /// The trailing yaw is the azimuth of the last camera place about the new pivot, the turn added: a creature walking on
    /// along +x from a camera behind it (at -x) leaves the camera directly behind it, and one that steps aside leaves the old
    /// place seen from the new side.
    #[test]
    fn the_trailing_yaw_is_the_azimuth_of_the_old_place_about_the_new_pivot() {
        let behind = trail_yaw(Vec3::new(-3.0, 0.0, 5.0), Vec3::new(1.0, 0.0, 1.8), 0.0);
        assert!((behind.abs() - PI).abs() < 1e-5, "{behind}");
        // The creature is 3 m to the +y side: the old place is (-3, -3) from it.
        let side = trail_yaw(Vec3::new(-3.0, 0.0, 5.0), Vec3::new(0.0, 3.0, 1.8), 0.0);
        assert!((side - (-3.0_f32).atan2(-3.0)).abs() < 1e-5, "{side}");
        // This frame's turn is added.
        let turned = trail_yaw(Vec3::new(-3.0, 0.0, 5.0), Vec3::new(1.0, 0.0, 1.8), 0.1);
        assert!((turned - (behind + 0.1)).abs() < 1e-6);
    }

    /// `CameraRig::UpdateOrbit` (0x006C2C20, 0x006C2D24..0x006C2D63): the lagged pitch is held to the rig's range, however
    /// hard the tilt.
    #[test]
    fn update_orbit_0x006c2c20_clamps_the_pitch_to_the_rigs_range() {
        let mut up = Camera::default();
        for _ in 0..100 {
            up.orbit_frame(0.0, -ORBIT_RATE_MAX, MANAGER_STEP);
        }
        assert_eq!(up.pitch, degrees_to_radians(PITCH_MAX));
        let mut down = Camera::default();
        for _ in 0..100 {
            down.orbit_frame(0.0, ORBIT_RATE_MAX, MANAGER_STEP);
        }
        assert_eq!(down.pitch, degrees_to_radians(PITCH_MIN));
    }

    /// `CameraRig::GetOrbitRadius` (0x006C2360): (1 - s) far + s close, by the scene's zoom: the far radius at the tactical
    /// end, the close one at the close end, between them on the line.
    #[test]
    fn get_orbit_radius_0x006c2360_blends_far_and_close_by_the_scene_zoom() {
        let at = |zoom: f32| {
            Camera {
                zoom,
                ..Camera::default()
            }
            .get_orbit_radius()
        };
        assert_eq!(at(-1.0), FAR_RADIUS);
        assert_eq!(at(1.0), CLOSE_RADIUS);
        assert_eq!(at(0.0), 0.5 * FAR_RADIUS + CLOSE_RADIUS * 0.5);
    }

    /// `CameraRig::UpdateOrbit` (0x006C2F46..0x006C2F6C): the countdown runs down by each substep, not by the frame at once.
    /// At dt = 0.02 (0.015 then 0.005) a countdown of 0.016 is still 0.001 after the first substep and comes on in the second.
    #[test]
    fn update_orbit_0x006c2c20_the_trail_counts_down_in_the_substeps() {
        let mut cam = Camera::default();
        cam.trail.wait = 0.016;
        cam.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert!(cam.trail.following && cam.trail.wait < 0.0);
        let mut short = Camera::default();
        short.trail.wait = 0.03;
        short.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert!(!short.trail.following && (short.trail.wait - 0.01).abs() < 1e-6);
    }

    /// `CameraRig::UpdateOrbit` (0x006C2F78, 0x006C2FEF): with the trail on from the first substep, the yaw becomes the
    /// azimuth of the camera's last place (+0x70 copied over +0x80) about the centre plus the turn, stored over the rigid
    /// yaw. A trail that comes on only in a later substep swings about a place the rigid substeps already put at the stored
    /// yaw, so the frame keeps it. A trail that is off keeps the rigid yaw.
    #[test]
    fn update_orbit_0x006c2c20_the_yaw_is_the_trails_from_the_first_substep() {
        let previous = Vec3::new(-3.0, 0.0, 5.0);
        let pivot = Vec3::new(1.0, 2.0, 1.8);
        let frame = |trail: Trail| {
            let mut cam = Camera {
                yaw: 0.7,
                trail,
                placed: Some(previous),
                turned: 0.1,
                ..Camera::default()
            };
            cam.update_orbit(pivot, 3.0, 0.02);
            (cam.yaw, cam.turned)
        };
        let on = frame(Trail {
            following: true,
            wait: -1.0,
        });
        assert_eq!(on, (trail_yaw(previous, pivot, 0.1), 0.0));
        let first = frame(Trail {
            following: false,
            wait: 0.01,
        });
        assert_eq!(first.0, trail_yaw(previous, pivot, 0.1), "on in the first substep");
        let later = frame(Trail {
            following: false,
            wait: 0.016,
        });
        assert_eq!(later.0, 0.7, "on only in the second substep");
        assert_eq!(frame(Trail::default()).0, 0.7, "off");
    }

    /// `CameraRig::UpdateOrbit` (0x006C2FCA..0x006C2FDE): the orbit's place (+0x80) is the centre plus
    /// `FromSpherical(radius, yaw, pitch)`.
    #[test]
    fn update_orbit_0x006c2c20_places_the_orbit_about_the_centre() {
        let mut cam = Camera {
            yaw: 0.4,
            pitch: 1.1,
            ..Camera::default()
        };
        let pivot = Vec3::new(5.0, -2.0, 1.8);
        let raw = cam.update_orbit(pivot, 7.0, 1.0 / 60.0);
        assert_eq!(raw, pivot + from_spherical(7.0, 0.4, 1.1));
    }

    /// `CameraRig::Update` (0x006C4C96): before the records run the orbit's place (+0x80) is the camera's last place
    /// (+0x70), pulled in, so a trailing orbit swings about where the camera was put, not about the un-pulled orbit place.
    /// Off the pivot's line the two azimuths differ once the creature has moved.
    #[test]
    fn camera_rig_update_0x006c4c60_the_trail_swings_about_the_cameras_last_place() {
        let start = Vec3::new(0.0, 0.0, 0.0);
        let raw = Vec3::new(10.0, 0.0, 0.0);
        let mut cam = Camera {
            pull: 4.0,
            easing: Some((Vec3::ZERO, 0.0, 1.0)),
            ..Camera::default()
        };
        let placed = cam.pull_in(None, raw, start, 0.1);
        assert_eq!(placed, Vec3::new(6.0, 0.0, 0.0));
        cam.trail = Trail {
            following: true,
            wait: -1.0,
        };
        let moved = Vec3::new(3.0, 3.0, 0.0);
        cam.update_orbit(moved, 10.0, 0.02);
        assert_eq!(cam.yaw, trail_yaw(placed, moved, 0.0));
        assert_ne!(cam.yaw, trail_yaw(raw, moved, 0.0));
    }

    /// `CameraRig::Update` (0x006C4C6C, 0x00C038F4): the frame's step is held to the manager's 0.15 s for the release
    /// too: a 5 s frame lets the pull out by min(speed, 15) times 0.15, and grows the speed by 10 times 0.15.
    #[test]
    fn camera_rig_update_0x006c4c60_caps_the_step_at_the_managers() {
        let run = |dt: f32| {
            let mut cam = Camera {
                pull: 5.0,
                release: 4.0,
                ..Camera::default()
            };
            cam.pull_in(None, Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO, dt);
            (cam.pull, cam.release)
        };
        let (pull, release) = run(5.0);
        assert!((pull - (5.0 - 4.0 * MANAGER_STEP)).abs() < 1e-5);
        assert!((release - (4.0 + RELEASE_GAIN * MANAGER_STEP)).abs() < 1e-5);
        assert_eq!(run(5.0), run(MANAGER_STEP));
        assert_eq!(MANAGER_STEP, 0.15);
    }

    /// `CameraRig::Update` (0x006C4E1F..0x006C4E6A): the camera's place (+0x70) is the orbit's place plus the way toward
    /// the pivot (`GetOrbitDirection` 0x006C31F0) times the pull as the collision left it, before the release.
    #[test]
    fn camera_rig_update_0x006c4c60_places_the_camera_by_the_pull_toward_the_pivot() {
        let mut cam = Camera {
            pull: 2.0,
            release: 5.0,
            ..Camera::default()
        };
        let (raw, pivot) = (Vec3::new(0.0, 6.0, 8.0), Vec3::new(0.0, 0.0, 0.0));
        let camera = cam.pull_in(None, raw, pivot, 0.1);
        assert!((camera - Vec3::new(0.0, 4.8, 6.4)).length() < 1e-5);
        assert_eq!(cam.placed, Some(camera));
        assert!(cam.pull < 2.0, "the release ran after the place was set");
    }

    /// `CameraRig::Update` (0x006C4E7C): the release runs after the camera is placed, its sweep from that new place.
    #[test]
    fn camera_rig_update_0x006c4c60_the_release_sweeps_from_the_new_place() {
        let scene = Swept(std::cell::RefCell::new(Vec::new()));
        let mut cam = Camera {
            zoom: 1.0,
            pull: 2.0,
            release: 5.0,
            ..Camera::default()
        };
        let (raw, pivot) = (Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO);
        let camera = cam.pull_in(Some(&scene), raw, pivot, 0.1);
        let swept = scene.0.borrow();
        assert_eq!(swept.len(), 2);
        assert_eq!((swept[0].0, swept[0].1), (pivot, raw), "the pull-in first");
        assert_eq!(swept[1].0, camera, "then the release, from the camera's new place");
    }

    /// `CameraRig::Update` (0x006C4E83, 0x006C4E8D): the orbit's rates are zeroed after the frame, so a turn the input
    /// gave once reaches the trail in one frame and not the next.
    #[test]
    fn camera_rig_update_0x006c4c60_a_turn_is_spent_in_one_frame() {
        let previous = Vec3::new(-3.0, 1.0, 0.0);
        let mut cam = Camera {
            trail: Trail {
                following: true,
                wait: -1.0,
            },
            placed: Some(previous),
            turned: 0.2,
            ..Camera::default()
        };
        cam.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert_eq!(cam.yaw, trail_yaw(previous, Vec3::ZERO, 0.2));
        assert_eq!(cam.turned, 0.0);
        cam.placed = Some(previous);
        cam.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert_eq!(cam.yaw, trail_yaw(previous, Vec3::ZERO, 0.0));
    }

    /// `CameraRig::Update` (0x006C4DFC..0x006C4E1A): mode 1, the close view, runs the pull-in's sweep from the pivot; mode
    /// 3, the tactical end outside a level of rooms, the tactical sphere test alone; the band and a level of rooms' far
    /// end neither.
    #[test]
    fn camera_rig_update_0x006c4c60_runs_the_collision_of_its_mode() {
        #[derive(Default)]
        struct Asked(std::cell::Cell<(u32, u32)>);
        impl Sweeps for Asked {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                let (s, p) = self.0.get();
                self.0.set((s + 1, p));
                None
            }
            fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
                true
            }
            fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
                let (s, p) = self.0.get();
                self.0.set((s, p + 1));
                true
            }
        }
        let asked = |tactical: bool, zoom: f32, room_level: bool| {
            let scene = Asked::default();
            let mut cam = Camera {
                tactical_view: tactical,
                zoom,
                setting: zoom,
                room_level,
                ..Camera::default()
            };
            cam.update_collision_mode();
            cam.pull_in(Some(&scene), Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
            scene.0.get()
        };
        assert_eq!(asked(false, 1.0, false), (1, 0), "mode 1");
        assert_eq!(asked(true, -1.0, false), (0, 1), "mode 3");
        assert_eq!(asked(true, 0.0, false), (0, 0), "mode 2");
        assert_eq!(asked(true, -1.0, true), (0, 0), "mode 0");
    }

    /// A camera at the eased zoom `zoom`, in a level of rooms or not, after `UpdateCollisionMode` wrote the rig's mode.
    fn zoomed(zoom: f32, room_level: bool) -> Camera {
        let mut cam = Camera {
            zoom,
            setting: zoom,
            room_level,
            ..Camera::default()
        };
        cam.update_collision_mode();
        cam
    }

    /// `UpdateCollisionMode` (0x0076F0F3..0x0076F10E): an eased zoom at or above `s_closeViewZoom` (0x00C0DFFC) is
    /// mode 1, the close view.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_close_from_the_close_view_zoom() {
        for zoom in [CLOSE_VIEW_ZOOM, 0.75, 1.0] {
            assert_eq!(zoomed(zoom, false).collision_mode, CollisionMode::Close, "zoom {zoom}");
        }
        assert_eq!(CollisionMode::Close as i32, 1);
    }

    /// `UpdateCollisionMode` (0x0076F102): strictly under 0.5 and off the tactical end -1 is mode 2, the band.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_the_band_under_the_close_view_zoom() {
        for zoom in [0.49, 0.0, -0.5, -0.999] {
            assert_eq!(zoomed(zoom, false).collision_mode, CollisionMode::Band, "zoom {zoom}");
        }
        assert_eq!(CollisionMode::Band as i32, 2);
    }

    /// `UpdateCollisionMode` (0x0076F0D4..0x0076F0DF): at the tactical end -1 in a level of rooms (+0x9D) the mode is 0.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_none_at_the_end_in_a_level_of_rooms() {
        assert_eq!(zoomed(-1.0, true).collision_mode, CollisionMode::Rooms);
        assert_eq!(CollisionMode::Rooms as i32, 0);
    }

    /// `UpdateCollisionMode` (0x0076F0E9): at the tactical end -1 in a level not of rooms the mode is 3.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_tactical_at_the_end_outside_rooms() {
        assert_eq!(zoomed(-1.0, false).collision_mode, CollisionMode::Tactical);
        assert_eq!(CollisionMode::Tactical as i32, 3);
    }

    /// `UpdateCollisionMode` reads the eased zoom (`Zoom` 0x007EE7E0 at 0x0076F0B4), not the setting (+0x48) nor the
    /// view flag (+0x90): the setting at -1 with the flag up leaves the close view's mode while the eased zoom is close,
    /// and the pull-in sweeps; the eased zoom at -1 is the tactical mode with the setting and flag the close view's.
    #[test]
    fn update_collision_mode_0x0076f0b0_reads_the_eased_zoom_not_the_setting_or_flag() {
        let mut close = Camera {
            zoom: 0.8,
            setting: -1.0,
            tactical_view: true,
            collision_mode: CollisionMode::Tactical,
            ..Camera::default()
        };
        close.update_collision_mode();
        assert_eq!(close.collision_mode, CollisionMode::Close);
        let scene = Swept(std::cell::RefCell::new(Vec::new()));
        close.pull_in(Some(&scene), Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
        assert!(!scene.0.borrow().is_empty(), "mode 1 sweeps from the pivot");
        let mut far = Camera {
            zoom: -1.0,
            setting: 1.0,
            tactical_view: false,
            ..Camera::default()
        };
        far.update_collision_mode();
        assert_eq!(far.collision_mode, CollisionMode::Tactical);
    }

    /// `CameraControllerExplore::Update` (0x007714B0, the CALL at 0x0077151E) stores the mode in the rig (+0x30) from the
    /// zoom before `CameraRig::Update` (0x006C4C60) eases it: on the frame the ease crosses `s_closeViewZoom` upward the
    /// mode is still the band's and the pull-in sweeps nothing; the next update writes the close view's, and it sweeps.
    /// Between updates the stored mode stays whatever the zoom is set to.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_stored_from_the_zoom_before_the_rigs_ease() {
        let mut cam = Camera {
            zoom: 0.49,
            setting: 1.0,
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.1);
        assert!(cam.zoom >= CLOSE_VIEW_ZOOM, "the ease crossed, zoom {}", cam.zoom);
        assert_eq!(cam.collision_mode, CollisionMode::Band);
        let scene = Swept(std::cell::RefCell::new(Vec::new()));
        cam.pull_in(Some(&scene), Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
        assert!(scene.0.borrow().is_empty(), "mode 2 sweeps nothing");
        cam.zoom_frame(NO_INPUT, None, 0.1);
        assert_eq!(cam.collision_mode, CollisionMode::Close);
        cam.pull_in(Some(&scene), Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
        assert!(!scene.0.borrow().is_empty(), "mode 1 sweeps from the pivot");
        cam.zoom = -1.0;
        assert_eq!(
            cam.collision_mode,
            CollisionMode::Close,
            "the rig keeps the mode until the next update"
        );
    }

    /// `UpdateCollisionMode`'s compares on a NaN zoom (0x0076F0D2 JP, 0x0076F100 JNZ): unequal to the end and not
    /// under 0.5, so mode 1.
    #[test]
    fn update_collision_mode_0x0076f0b0_a_nan_zoom_is_close() {
        assert_eq!(zoomed(f32::NAN, true).collision_mode, CollisionMode::Close);
        assert_eq!(zoomed(f32::NAN, false).collision_mode, CollisionMode::Close);
    }

    /// `UpdateCollisionMode` tests +0x9D only at the tactical end (0x0076F0D4): in the close view and the band a level
    /// of rooms changes nothing.
    #[test]
    fn update_collision_mode_0x0076f0b0_rooms_count_only_at_the_end() {
        assert_eq!(zoomed(1.0, true).collision_mode, CollisionMode::Close);
        assert_eq!(zoomed(0.0, true).collision_mode, CollisionMode::Band);
    }

    /// `UpdateCollisionMode` passes `SetCollisionMode` no clear (PUSH 0x0 at 0x0076F0C6): a change of mode keeps the
    /// pull, which the rig's release then lets out by its speed alone (none here).
    #[test]
    fn update_collision_mode_0x0076f0b0_keeps_the_pull() {
        let mut cam = Camera {
            zoom: 0.0,
            setting: 0.0,
            pull: 3.0,
            release: 0.0,
            ..Camera::default()
        };
        cam.update_collision_mode();
        assert_eq!(cam.collision_mode, CollisionMode::Band);
        assert_eq!((cam.pull, cam.release), (3.0, 0.0));
        cam.pull_in(None, Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
        assert_eq!(cam.pull, 3.0);
    }

    /// The release's gain (0x006C35A0) is the band's only in mode 2: at the far end of a level of rooms (mode 0) it grows
    /// by the plain gain, in the band by the gain times `RELEASE_BAND`.
    #[test]
    fn update_collision_mode_0x0076f0b0_the_bands_release_is_mode_twos() {
        let grown = |zoom: f32, room_level: bool| {
            let mut cam = Camera {
                pull: 3.0,
                release: 0.0,
                ..zoomed(zoom, room_level)
            };
            cam.pull_in(None, Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, 0.1);
            cam.release
        };
        assert!((grown(-1.0, true) - RELEASE_GAIN * 0.1).abs() < 1e-6);
        assert!((grown(0.0, false) - RELEASE_GAIN * RELEASE_BAND * 0.1).abs() < 1e-5);
    }

    /// `CameraRig::UpdateOrbit` (0x006C2C8A..0x006C2CE9, 0x006C2D86): in each substep the yaw's speed becomes
    /// v + (60 rate - 20 v) h and the yaw turns by v h; the rate is the input's negated (+0x44). At 0.02 s the substeps are
    /// 0.015 and 0.005.
    #[test]
    fn update_orbit_0x006c2c20_lags_the_turn_in_each_substep() {
        let mut cam = Camera {
            yaw: 0.5,
            yaw_speed: 0.25,
            ..Camera::default()
        };
        cam.orbit_frame(-2.0, 0.0, 0.02);
        let (mut v, mut turn) = (0.25_f32, 0.0_f32);
        for h in [0.015_f32, 0.005] {
            v += (60.0 * 2.0 - 20.0 * v) * h;
            turn += v * h;
        }
        assert!((cam.yaw_speed - v).abs() < 1e-5, "{} {v}", cam.yaw_speed);
        assert!((cam.yaw - (0.5 + turn)).abs() < 1e-6, "{} {turn}", cam.yaw);
        assert!((cam.turned - turn).abs() < 1e-6);
    }

    /// `CameraRig::UpdateOrbit` (0x006C2D0C..0x006C2D63): the pitch is held to the rig's range in each substep. A pitch at
    /// the top whose speed still carries it up in the first substep and turns back in the next comes down from the top by
    /// the later substeps' moves alone: the first substep's move past the limit is lost, not summed with them.
    #[test]
    fn update_orbit_0x006c2c20_clamps_the_pitch_in_each_substep() {
        let top = degrees_to_radians(PITCH_MAX);
        let mut cam = Camera {
            pitch: top,
            pitch_speed: 2.0,
            ..Camera::default()
        };
        // The tilt's rate 1 reaches the rig as -1 (+0x48).
        cam.orbit_frame(0.0, 1.0, 0.04);
        let (mut v, mut pitch, mut summed) = (2.0_f32, top, 0.0_f32);
        for h in substeps(0.04) {
            v += (-60.0 - 20.0 * v) * h;
            pitch = (pitch + v * h).min(top);
            summed += v * h;
        }
        assert!((cam.pitch - pitch).abs() < 1e-6, "{} {pitch}", cam.pitch);
        assert!((cam.pitch_speed - v).abs() < 1e-5);
        // The first substep goes up 0.0075, the rest come down further than that in all.
        assert!(pitch < top - 0.005 && pitch < top + summed - 0.005, "{pitch} {summed}");
    }

    /// `CameraRig::UpdateOrbit` (0x006C2DB5..0x006C2E9A): the scene's zoom within 1e-6 of the goal becomes the goal with the
    /// speed 0; else the speed grows by 20 x the gap a second (0x00C038D4) to at most 2 (0x00C038D0) and the zoom moves by
    /// min(speed h, gap) toward the goal, either way. The gap is the scene's, half of the setting's scale.
    #[test]
    fn update_orbit_0x006c2c20_eases_the_scene_zoom_to_its_goal() {
        let (mut zoom, mut speed) = (0.5_f32, 1.5_f32);
        ease_zoom(&mut zoom, &mut speed, 0.5 + 1e-6, 0.01);
        assert_eq!((zoom, speed), (0.5 + 1e-6, 0.0));
        // One substep of 0.01 s, the gap 1 in the scene's scale: the speed 0.2, the move 0.002 of it, down.
        let (mut zoom, mut speed) = (1.0_f32, 0.0_f32);
        ease_zoom(&mut zoom, &mut speed, -1.0, 0.01);
        assert!(
            (speed - 0.2).abs() < 1e-6 && (zoom - (1.0 - 0.004)).abs() < 1e-6,
            "{zoom} {speed}"
        );
        // The speed stops at the top speed.
        let (mut zoom, mut speed) = (1.0_f32, 1.95_f32);
        ease_zoom(&mut zoom, &mut speed, -1.0, 0.01);
        assert_eq!(speed, 2.0);
        assert!((zoom - (1.0 - 0.04)).abs() < 1e-6, "{zoom}");
        // A move never passes the goal.
        let (mut zoom, mut speed) = (0.0_f32, 2.0_f32);
        ease_zoom(&mut zoom, &mut speed, 0.01, 0.01);
        assert!((zoom - 0.01).abs() < 1e-6, "{zoom}");
    }

    /// `CameraRig::UpdateOrbit` (0x006C2F46..0x006C2F50): a countdown under 0 does not run, and the trail is as its byte
    /// says; a countdown of exactly 0 does run and turns the trail on.
    #[test]
    fn update_orbit_0x006c2c20_a_negative_countdown_does_not_run() {
        let mut cam = Camera::default();
        cam.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert_eq!(cam.trail, Trail::default());
        let mut zero = Camera::default();
        zero.trail.wait = 0.0;
        zero.update_orbit(Vec3::ZERO, 3.0, 0.02);
        assert!(zero.trail.following && zero.trail.wait < 0.0);
    }

    /// `CameraRig::UpdateOrbit` with the frame's lag before it (0x006C2D86, 0x006C2FAB): with the trail off, the orbit's
    /// place is at the stored yaw plus the frame's turn and at the lagged pitch.
    #[test]
    fn update_orbit_0x006c2c20_the_rigid_place_is_at_the_lagged_yaw_and_pitch() {
        let mut cam = Camera {
            yaw: 0.4,
            pitch: 1.1,
            ..Camera::default()
        };
        cam.orbit_frame(-1.0, -0.5, 0.02);
        let (yaw, pitch) = (cam.yaw, cam.pitch);
        assert!(yaw > 0.4 && pitch > 1.1);
        let pivot = Vec3::new(1.0, 2.0, 1.8);
        let raw = cam.update_orbit(pivot, 7.0, 0.02);
        assert_eq!(raw, pivot + from_spherical(7.0, yaw, pitch));
        assert_eq!((cam.yaw, cam.turned), (yaw, 0.0));
    }

    /// A switch of control in the close view between creatures of different heights (`BeginFocusEase` 0x007707D0): the
    /// pivot's height goes from the old height to the camera's on the ease's sine curve and over the ease's time, not at the
    /// camera's own 0.15 s ease; a second switch during the ease starts from where the ramp is; a snap leaves both running.
    #[test]
    fn a_switch_ramps_the_pivot_height_with_the_ease() {
        let mut cam = Camera {
            height: 1.3,
            ..Camera::default()
        };
        // A dwarf at 1.3 m to a human 6 m away at 1.8 m: an ease of 0.6 (1 - 6/15) = 0.36 s.
        cam.target_switched(Vec3::new(0.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0));
        let (_, _, length) = cam.easing.unwrap();
        assert!((length - 0.36).abs() < 1e-5);
        cam.height = 1.8;
        let half = cam.step_height_ramp(length / 2.0);
        assert!((half - 1.55).abs() < 1e-4, "half way on the sine curve: {half}");
        // A second switch half way starts from the ramp's value, not the camera's height.
        cam.step_ease(Vec3::new(6.0, 0.0, 0.0), length / 2.0);
        cam.target_switched(Vec3::new(6.0, 0.0, 0.0), Vec3::new(8.0, 0.0, 0.0));
        assert_eq!(cam.height_ramp.map(|r| r.0), Some(half));
        // A snap neither stops the ease nor the ramp.
        cam.snap_to_target(Vec3::new(8.0, 0.0, 0.0));
        assert!(cam.easing.is_some() && cam.height_ramp.is_some());
        // At its end the pivot is the camera's height and the ramp is done.
        let end = cam.step_height_ramp(1.0);
        assert_eq!((end, cam.height_ramp), (1.8, None));
        assert_eq!(cam.step_height_ramp(0.1), 1.8);
    }

    /// `CenterOnMainPartyMemberMessage` (0x0070C0E0) calls the explore controller's slot 0x20 (0x0070C0F3), `SnapToTarget`
    /// (0x0076FCE0): the pan and a grab's drag go to zero at once (`ClearPan` 0x0076EC00), the grab keeps its pixel, and
    /// a running ease and its height ramp go on.
    #[test]
    fn center_on_main_party_member_0x0070c0e0_snaps_and_clears_the_pan() {
        let mut cam = Camera {
            pan: Vec2::new(3.0, -4.0),
            pan_rise: 0.5,
            grab: Some(([100, 200], Vec2::new(1.0, 2.0))),
            ..easing_at(Vec3::new(1.0, 1.0, 1.0))
        };
        cam.snap_to_target(Vec3::new(2.0, 3.0, 0.0));
        assert_eq!((cam.pan, cam.pan_rise), (Vec2::ZERO, 0.0));
        assert_eq!(cam.grab, Some(([100, 200], Vec2::ZERO)));
        assert_eq!(cam.easing, Some((Vec3::new(9.0, 9.0, 9.0), 0.1, 0.5)));
        assert_eq!(cam.height_ramp, Some((2.0, 0.1, 0.5)));
        assert_eq!(cam.eased_at, Some(Vec3::new(1.0, 1.0, 1.0)));
    }

    /// The message is handled every time (AL = 1 at 0x0070C0F5, after the call whatever it did): a snap with no pan and no
    /// grab leaves the camera as it was, and a second snap is the same as one.
    #[test]
    fn center_on_main_party_member_0x0070c0e0_snaps_with_nothing_to_clear() {
        let mut cam = Camera::default();
        let at = Vec3::new(1.0, 2.0, 0.0);
        cam.snap_to_target(at);
        assert_eq!((cam.pan, cam.pan_rise, cam.grab), (Vec2::ZERO, 0.0, None));
        cam.pan = Vec2::new(2.0, 2.0);
        cam.snap_to_target(at);
        cam.snap_to_target(at);
        assert_eq!((cam.pan, cam.pan_rise, cam.grab), (Vec2::ZERO, 0.0, None));
        assert_eq!(cam.focus, Some(at));
    }

    /// `SnapToTarget` (0x0076FCE0): the creature found (`FindCreature` 0x007EE810), its place (+0x120) becomes the focus
    /// (+0x70) at once (`MOVAPS` 0x0076FCF0..0x0076FCF7), with no ease begun.
    #[test]
    fn snap_to_target_0x0076fce0_puts_the_focus_on_the_creature_at_once() {
        let mut cam = Camera {
            focus: Some(Vec3::new(-5.0, 7.0, 1.0)),
            ..Camera::default()
        };
        let at = Vec3::new(12.0, -3.0, 2.5);
        cam.snap_to_target(at);
        assert_eq!(cam.focus, Some(at));
        assert_eq!((cam.easing, cam.height_ramp), (None, None));
    }

    /// The snap writes the focus (+0x70) and the pan and not the last target's place (+0x80, `UpdateFocus`'s at
    /// 0x0077148F).
    #[test]
    fn snap_to_target_0x0076fce0_keeps_the_last_targets_place() {
        let mut cam = Camera::default();
        cam.update_focus(Vec3::new(1.0, 2.0, 0.0), 0.01);
        let was = cam.target_was;
        assert_eq!(was, Some(Vec2::new(1.0, 2.0)));
        cam.snap_to_target(Vec3::new(30.0, 40.0, 0.0));
        assert_eq!(cam.target_was, was);
    }

    /// `ClearPan` (0x0076EC00) from the snap: the pan, its height and a grab's drag zeroed, the grab's anchor pixel kept.
    #[test]
    fn snap_to_target_0x0076fce0_clears_the_pan_and_the_grabs_drag() {
        let mut cam = Camera {
            pan: Vec2::new(3.0, -4.0),
            pan_rise: 0.5,
            grab: Some(([40, 60], Vec2::new(1.0, 2.0))),
            ..Camera::default()
        };
        cam.snap_to_target(Vec3::ZERO);
        assert_eq!((cam.pan, cam.pan_rise), (Vec2::ZERO, 0.0));
        assert_eq!(cam.grab, Some(([40, 60], Vec2::ZERO)));
        assert!(cam.is_pan_dragging());
    }

    /// The snap writes no ease (+0x160..+0x1AC): a running ease and its ramp go on, and the next `UpdateFocus`
    /// (0x00771250) takes the focus back to the ease's place from the snapped one.
    #[test]
    fn snap_to_target_0x0076fce0_a_running_ease_goes_on_and_takes_the_focus_back() {
        let mut cam = easing_at(Vec3::new(1.0, 1.0, 1.0));
        let (easing, ramp) = (cam.easing, cam.height_ramp);
        let at = Vec3::new(20.0, 0.0, 0.0);
        cam.snap_to_target(at);
        assert_eq!(cam.focus, Some(at));
        assert_eq!((cam.easing, cam.height_ramp), (easing, ramp));
        let focus = cam.update_focus(at, 0.01);
        assert_ne!(focus, at, "the ease's place, not the snapped creature's");
        assert_eq!(cam.focus, Some(focus));
    }

    /// Beyond 15 m a switch during an ease stops the ease and its ramp; with no ease running nothing starts.
    #[test]
    fn a_far_switch_cuts() {
        let mut cam = Camera::default();
        cam.target_switched(Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
        assert!(cam.easing.is_none() && cam.height_ramp.is_none());
        cam.target_switched(Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0));
        cam.step_ease(Vec3::new(5.0, 0.0, 0.0), 0.05);
        cam.target_switched(Vec3::new(5.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0));
        assert!(cam.easing.is_none() && cam.height_ramp.is_none());
    }

    /// A camera with an ease running: from `(9, 9, 9)`, 0.1 s of 0.5 s gone, its place at `eased`, its ramp at 0.9.
    fn easing_at(eased: Vec3) -> Camera {
        Camera {
            easing: Some((Vec3::new(9.0, 9.0, 9.0), 0.1, 0.5)),
            eased_at: Some(eased),
            height_ramp: Some((2.0, 0.1, 0.5)),
            ramped: 0.9,
            height: 1.7,
            ..Camera::default()
        }
    }

    /// `BeginFocusEase` 0x007707D0 in the tactical view (+0x90 set, 0x007707D4): no ease begins, and a running one, its
    /// place and its ramp are left as they were.
    #[test]
    fn begin_focus_ease_0x007707d0_tactical_view_touches_no_ease() {
        let mut cam = Camera {
            tactical_view: true,
            ..easing_at(Vec3::ZERO)
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!(cam.easing, Some((Vec3::new(9.0, 9.0, 9.0), 0.1, 0.5)));
        assert_eq!(cam.eased_at, Some(Vec3::ZERO));
        assert_eq!((cam.height_ramp, cam.ramped), (Some((2.0, 0.1, 0.5)), 0.9));
        let mut cam = Camera {
            tactical_view: true,
            ..Camera::default()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!((cam.easing, cam.eased_at, cam.height_ramp), (None, None, None));
    }

    /// `BeginFocusEase` 0x007707D0, no ease running, the new creature within 15 m: the ease begins at the old creature
    /// with no time gone, and `VectorEase::Start` (0x0076EE34) puts the ease's place (+0x160) there.
    #[test]
    fn begin_focus_ease_0x007707d0_near_begins_at_the_old_creature() {
        let from = Vec3::new(1.0, 2.0, 0.0);
        let mut cam = Camera::default();
        cam.target_switched(from, Vec3::new(4.0, 6.0, 0.0));
        let (start, done, _) = cam.easing.unwrap();
        assert_eq!((start, done), (from, 0.0));
        assert_eq!(cam.eased_at, Some(from));
    }

    /// `BeginFocusEase` 0x007707D0: the ease lasts max(0.3, 0.6 (1 - d / 15)) s (0x00770926..0x00770945).
    #[test]
    fn begin_focus_ease_0x007707d0_length_falls_with_distance_to_a_floor() {
        let length = |d: f32| {
            let mut cam = Camera::default();
            cam.target_switched(Vec3::ZERO, Vec3::new(d, 0.0, 0.0));
            cam.easing.unwrap().2
        };
        assert_eq!(length(0.0), FOCUS_EASE_SECONDS);
        assert!((length(5.0) - 0.4).abs() < 1e-6, "{}", length(5.0));
        assert_eq!(length(7.5), FOCUS_EASE_MIN_SECONDS);
        assert_eq!(length(10.0), FOCUS_EASE_MIN_SECONDS);
    }

    /// `BeginFocusEase` 0x007707D0: at exactly 15 m the ease still begins (d <= 15, 0x00770921), at the floor's length.
    #[test]
    fn begin_focus_ease_0x007707d0_exactly_the_max_distance_eases() {
        let mut cam = Camera::default();
        cam.target_switched(Vec3::ZERO, Vec3::new(FOCUS_EASE_MAX_DISTANCE, 0.0, 0.0));
        assert_eq!(cam.easing.map(|e| e.2), Some(FOCUS_EASE_MIN_SECONDS));
        assert!(cam.height_ramp.is_some());
    }

    /// `BeginFocusEase` 0x007707D0, no ease running: the height ramp begins with the ease, as long, from the camera's
    /// height (+0x2C, 0x00770975), no time gone.
    #[test]
    fn begin_focus_ease_0x007707d0_ramp_begins_at_the_cameras_height() {
        let mut cam = Camera {
            height: 1.7,
            ramped: 0.9,
            ..Camera::default()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        let length = cam.easing.unwrap().2;
        assert_eq!(cam.height_ramp, Some((1.7, 0.0, length)));
        assert_eq!(cam.ramped, 1.7);
    }

    /// `BeginFocusEase` 0x007707D0 with an ease running: the distance is from the ease's place (+0x160, 0x00770818), the
    /// new ease starts there, and the ramp starts from its value (+0x19C, 0x007708DB). The old creature is 100 m away,
    /// which would cut, and the ease's place 5 m, which eases 0.4 s.
    #[test]
    fn begin_focus_ease_0x007707d0_running_starts_from_the_eased_place() {
        let mut cam = easing_at(Vec3::ZERO);
        cam.target_switched(Vec3::new(100.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
        let (start, done, length) = cam.easing.unwrap();
        assert_eq!((start, done), (Vec3::ZERO, 0.0));
        assert!((length - 0.4).abs() < 1e-6, "{length}");
        assert_eq!(cam.height_ramp, Some((0.9, 0.0, length)));
        assert_eq!(cam.ramped, 0.9);
    }

    /// `BeginFocusEase` 0x007707D0 with an ease running and the new creature over 15 m from its place: the ease and its
    /// ramp stop (0x00770841..0x00770874), the ease's place and the ramp's value (+0x19C) left as they were; the old
    /// creature being near changes nothing.
    #[test]
    fn begin_focus_ease_0x007707d0_running_and_far_stops_the_ease() {
        let mut cam = easing_at(Vec3::ZERO);
        cam.target_switched(Vec3::new(19.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 0.0));
        assert_eq!((cam.easing, cam.height_ramp), (None, None));
        assert_eq!(cam.eased_at, Some(Vec3::ZERO));
        assert_eq!(cam.ramped, 0.9);
    }

    /// `BeginFocusEase` 0x007707D0, no ease running and the new creature over 15 m away (0x00770924): nothing starts and
    /// nothing changes.
    #[test]
    fn begin_focus_ease_0x007707d0_idle_and_far_changes_nothing() {
        let mut cam = Camera {
            height: 1.7,
            ramped: 0.9,
            ..Camera::default()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(16.0, 0.0, 0.0));
        assert_eq!((cam.easing, cam.eased_at, cam.height_ramp), (None, None, None));
        assert_eq!(cam.ramped, 0.9);
        // A ramp still going with no ease (+0x1AC set, +0x188 clear) is not stopped: the exit at 0x007709A1 writes nothing.
        let mut cam = Camera {
            easing: None,
            ..easing_at(Vec3::new(1.0, 1.0, 1.0))
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(16.0, 0.0, 0.0));
        assert_eq!(cam.easing, None);
        assert_eq!(cam.eased_at, Some(Vec3::new(1.0, 1.0, 1.0)));
        assert_eq!((cam.height_ramp, cam.ramped), (Some((2.0, 0.1, 0.5)), 0.9));
    }

    /// `BeginFocusEase` 0x007707D0 measures with `Vector4f::Distance` (0x004519D0, the calls at 0x00770820 and
    /// 0x00770907): x, y and z. A creature 5 m straight up eases 0.4 s; one 12 m along and 12 m up is past 15 m, though
    /// 12 m on the ground, and begins nothing; with an ease running the height counts from its place as well.
    #[test]
    fn begin_focus_ease_0x007707d0_distance_counts_height() {
        let mut cam = Camera::default();
        cam.target_switched(Vec3::ZERO, Vec3::new(0.0, 0.0, 5.0));
        let length = cam.easing.unwrap().2;
        assert!((length - 0.4).abs() < 1e-6, "{length}");
        let mut cam = Camera::default();
        cam.target_switched(Vec3::ZERO, Vec3::new(12.0, 0.0, 12.0));
        assert_eq!((cam.easing, cam.height_ramp), (None, None));
        let mut cam = easing_at(Vec3::new(0.0, 0.0, -12.0));
        cam.target_switched(Vec3::ZERO, Vec3::new(12.0, 0.0, 0.0));
        assert_eq!((cam.easing, cam.height_ramp), (None, None));
    }

    /// `BeginFocusEase` 0x007707D0 twice before the ease's first step: the second starts from where the first began, the
    /// place `VectorEase::Start` (0x0076EE34) wrote, not the creature control left. From 0 to (3, 0, 0), then to
    /// (3, 4, 0): 5 m from the first ease's start, 0.4 s.
    #[test]
    fn begin_focus_ease_0x007707d0_a_second_switch_before_a_step_starts_where_the_first_did() {
        let mut cam = Camera::default();
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
        cam.target_switched(Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
        let (start, _, length) = cam.easing.unwrap();
        assert_eq!(start, Vec3::ZERO);
        assert!((length - 0.4).abs() < 1e-6, "{length}");
    }

    /// Fixture: where the old creature stood.
    const ORIGIN: Vec3 = Vec3::ZERO;
    /// Fixture: the creatures' places in the switch test, the game's x and y.
    const FIXTURE_NEAR: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    /// Fixture: see [`FIXTURE_NEAR`].
    const FIXTURE_OTHER: Vec3 = Vec3::new(7.0, 3.0, 0.0);
    /// Fixture: see [`FIXTURE_NEAR`].
    const FIXTURE_THIRD: Vec3 = Vec3::new(4.0, 6.0, 0.0);
    /// Fixture: the pan the camera held before the switch.
    const FIXTURE_PAN: Vec2 = Vec2::new(1.0, 2.0);
    /// Fixture: the focus of the second switch.
    const FIXTURE_FOCUS: Vec3 = Vec3::new(10.0, 10.0, 0.0);

    /// `OnTargetChanged` 0x007709B0 in the tactical view (0x007709CE): the pan alone, a running ease and its ramp go on and
    /// none begins; with no focus the pan is left; the new creature's place is stored (0x007709FA).
    #[test]
    fn on_target_changed_tactical_view_leaves_the_ease_going() {
        let mut cam = Camera::default();
        cam.target_switched(ORIGIN, FIXTURE_NEAR);
        assert!(cam.easing.is_some() && cam.height_ramp.is_some());
        cam.tactical_view = true;
        cam.pan = FIXTURE_PAN;
        cam.focus = None;
        cam.target_switched(FIXTURE_NEAR, FIXTURE_OTHER);
        assert_eq!(cam.pan, FIXTURE_PAN);
        assert!(cam.easing.is_some() && cam.height_ramp.is_some());
        assert_eq!(cam.target_was, Some(FIXTURE_OTHER.xy()));
        cam.focus = Some(FIXTURE_FOCUS);
        cam.target_switched(FIXTURE_OTHER, FIXTURE_THIRD);
        assert_eq!(
            cam.pan,
            Vec2::new(FIXTURE_FOCUS.x - FIXTURE_THIRD.x, FIXTURE_FOCUS.y - FIXTURE_THIRD.y)
        );
        assert!(cam.easing.is_some() && cam.height_ramp.is_some());
        // With none running, none begins.
        let mut cam = Camera {
            tactical_view: true,
            ..Camera::default()
        };
        cam.target_switched(ORIGIN, FIXTURE_NEAR);
        assert!(cam.easing.is_none() && cam.height_ramp.is_none());
    }

    /// A tactical camera with its focus at (10, 10, 2), a pan of (1, 2) and a pan height of 0.5.
    fn tactical_focused() -> Camera {
        Camera {
            tactical_view: true,
            focus: Some(Vec3::new(10.0, 10.0, 2.0)),
            pan: Vec2::new(1.0, 2.0),
            pan_rise: 0.5,
            ..Camera::default()
        }
    }

    /// `OnTargetChanged` 0x007709B0 in the tactical view: the pan is the focus (+0x70) less the new creature's place
    /// (0x007709D0..0x007709E0), so the view stays where it was.
    #[test]
    fn on_target_changed_0x007709b0_tactical_pan_is_focus_less_creature() {
        let mut cam = tactical_focused();
        cam.target_switched(Vec3::ZERO, Vec3::new(4.0, 6.0, 1.0));
        assert_eq!(cam.pan, Vec2::new(6.0, 4.0));
    }

    /// `OnTargetChanged` 0x007709B0 in the tactical view: the pan's height (+0x108) is zeroed (0x007709E7), not the focus's
    /// height less the creature's.
    #[test]
    fn on_target_changed_0x007709b0_tactical_zeroes_the_pan_height() {
        let mut cam = tactical_focused();
        cam.target_switched(Vec3::ZERO, Vec3::new(4.0, 6.0, 1.0));
        assert_eq!(cam.pan_rise, 0.0);
    }

    /// `OnTargetChanged` 0x007709B0 in the tactical view with a grab on: the offset goes into the pan's own lanes (+0x100,
    /// the grab's held pan) and the drag (+0xF0) stays over it; the grab's pixel is kept.
    #[test]
    fn on_target_changed_0x007709b0_tactical_keeps_a_grabs_drag() {
        let mut cam = Camera {
            // Held pan (1, 2), drag (0.5, -1): the pan seen is (1.5, 1).
            pan: Vec2::new(1.5, 1.0),
            grab: Some(([100, 200], Vec2::new(1.0, 2.0))),
            ..tactical_focused()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(4.0, 6.0, 1.0));
        assert_eq!(cam.grab, Some(([100, 200], Vec2::new(6.0, 4.0))));
        assert_eq!(cam.pan, Vec2::new(6.5, 3.0));
    }

    /// `OnTargetChanged` 0x007709B0 in the close view: the pan and its height are not touched, and `BeginFocusEase`
    /// (0x007709F5) eases from the old creature.
    #[test]
    fn on_target_changed_0x007709b0_close_view_eases_and_leaves_the_pan() {
        let mut cam = Camera {
            tactical_view: false,
            ..tactical_focused()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!((cam.pan, cam.pan_rise), (Vec2::new(1.0, 2.0), 0.5));
        assert_eq!(cam.easing.map(|e| (e.0, e.1)), Some((Vec3::ZERO, 0.0)));
    }

    /// `OnTargetChanged` 0x007709B0: both views store the new creature's place as the last target's (+0x80,
    /// 0x007709FA..0x00770A01), the close view also when the creature is too far to ease.
    #[test]
    fn on_target_changed_0x007709b0_stores_the_new_creatures_place() {
        let live = Vec3::new(40.0, -3.0, 1.0);
        for tactical_view in [false, true] {
            let mut cam = Camera {
                tactical_view,
                ..tactical_focused()
            };
            cam.target_switched(Vec3::ZERO, live);
            assert_eq!(cam.target_was, Some(Vec2::new(40.0, -3.0)), "tactical {tactical_view}");
        }
    }

    /// `OnTargetChanged` 0x007709B0 in the tactical view: no ease begins (`BeginFocusEase` is jumped over, 0x007709ED),
    /// and a running one, its place and its ramp go on.
    #[test]
    fn on_target_changed_0x007709b0_tactical_begins_no_ease() {
        let mut cam = tactical_focused();
        cam.target_switched(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!((cam.easing, cam.eased_at, cam.height_ramp), (None, None, None));
        let mut cam = Camera {
            tactical_view: true,
            focus: Some(Vec3::ZERO),
            ..easing_at(Vec3::new(1.0, 1.0, 1.0))
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(30.0, 0.0, 0.0));
        assert_eq!(cam.easing, Some((Vec3::new(9.0, 9.0, 9.0), 0.1, 0.5)));
        assert_eq!(
            (cam.eased_at, cam.height_ramp),
            (Some(Vec3::new(1.0, 1.0, 1.0)), Some((2.0, 0.1, 0.5)))
        );
    }

    /// `OnTargetChanged` 0x007709B0 in the tactical view before any focus: the pan and its height are left, and the new
    /// creature's place is still stored.
    #[test]
    fn on_target_changed_0x007709b0_tactical_without_focus_leaves_the_pan() {
        let mut cam = Camera {
            focus: None,
            ..tactical_focused()
        };
        cam.target_switched(Vec3::ZERO, Vec3::new(4.0, 6.0, 1.0));
        assert_eq!((cam.pan, cam.pan_rise), (Vec2::new(1.0, 2.0), 0.5));
        assert_eq!(cam.target_was, Some(Vec2::new(4.0, 6.0)));
    }

    /// `OnTargetChanged` 0x007709B0 chooses by the view flag (+0x90 against 1, 0x007709C7..0x007709CE) and nothing else:
    /// the same camera and creatures write the pan and begin no ease with it set, begin the ease and leave the pan with
    /// it clear, whatever the zoom.
    #[test]
    fn on_target_changed_0x007709b0_the_view_flag_chooses_the_branch() {
        for zoom in [-1.0, 1.0] {
            for tactical_view in [true, false] {
                let mut cam = Camera {
                    tactical_view,
                    zoom,
                    setting: zoom,
                    ..tactical_focused()
                };
                cam.target_switched(Vec3::ZERO, Vec3::new(4.0, 6.0, 1.0));
                let wrote_pan = cam.pan == Vec2::new(6.0, 4.0) && cam.pan_rise == 0.0;
                let kept_pan = cam.pan == Vec2::new(1.0, 2.0) && cam.pan_rise == 0.5;
                assert_eq!(
                    (wrote_pan, kept_pan, cam.easing.is_some()),
                    (tactical_view, !tactical_view, !tactical_view),
                    "tactical {tactical_view}, zoom {zoom}"
                );
            }
        }
    }

    /// `UpdateViewSwitch` (0x0076FBF0): the setting below 0.5 waits for the eased zoom; a notch back up before then keeps the
    /// close view; under 0.5 it snaps to -1 once, and the pitch is kept; coming in, it never stops under 0.5.
    #[test]
    fn the_zoom_out_waits_for_the_eased_zoom() {
        assert_eq!(view_switch(0.9, 0.4, false), (0.4, false, false));
        assert_eq!(view_switch(0.6, 0.5, false), (0.5, false, false));
        assert_eq!(view_switch(0.49, 0.4, false), (-1.0, true, true));
        assert_eq!(view_switch(0.4, -1.0, true), (-1.0, true, false));
        assert_eq!(view_switch(-1.0, -0.9, true), (0.5, true, false));
        assert_eq!(view_switch(-0.5, 0.4, true), (0.5, true, false));
        assert_eq!(view_switch(0.2, 0.8, true), (0.8, true, false));
        assert_eq!(view_switch(0.49, 0.8, false), (0.8, true, false));
        assert_eq!(view_switch(0.5, 0.8, true), (0.8, false, false));
    }

    /// `UpdateViewSwitch` (0x0076FC13, 0x0076FC5C, 0x0076FCA1): the eased zoom at or over `CLOSE_VIEW_ZOOM` leaves the
    /// setting as it is and clears the view flag, whatever the flag and the setting were.
    #[test]
    fn update_view_switch_at_or_over_the_line_leaves_the_setting_and_clears_the_flag() {
        for (zc, setting, flag) in [(CLOSE_VIEW_ZOOM, -1.0, true), (0.7, 0.2, false), (1.0, -0.5, true)] {
            assert_eq!(
                view_switch(zc, setting, flag),
                (setting, false, false),
                "{zc} {setting} {flag}"
            );
        }
    }

    /// `UpdateViewSwitch` (0x0076FC50-0x0076FC8F): under the line, the setting under it too and the flag clear, the setting
    /// snaps to the tactical end -1 (+0x64), the flag is set and the pitch is to be kept.
    #[test]
    fn update_view_switch_going_out_snaps_the_setting_to_the_tactical_end() {
        for setting in [0.49, 0.0, -0.9] {
            assert_eq!(view_switch(0.3, setting, false), (-1.0, true, true), "{setting}");
        }
    }

    /// `UpdateViewSwitch` (0x0076FC2B-0x0076FC4A): on the snap the rig's pitch is kept as degrees by the double at
    /// 0x00AF0E50 when none is kept (65505); a kept pitch is not overwritten.
    #[test]
    fn update_view_switch_keeps_the_pitch_in_degrees_only_once() {
        let mut cam = Camera {
            zoom: 0.4,
            setting: 0.3,
            tactical_view: false,
            pitch: 1.0,
            pitch_kept: None,
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.0);
        assert_eq!(cam.setting, -1.0);
        assert_eq!(cam.pitch_kept, Some((1.0 * DEGREES_PER_RADIAN) as f32));

        let mut cam = Camera {
            zoom: 0.4,
            setting: 0.3,
            tactical_view: false,
            pitch: 1.0,
            pitch_kept: Some(30.0),
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.0);
        assert_eq!(cam.pitch_kept, Some(30.0));
    }

    /// `UpdateViewSwitch` (0x0076FC5E-0x0076FC8F): under the line with the flag set and the setting above -1, the setting
    /// comes up to at least `CLOSE_VIEW_ZOOM`, a higher one kept; no pitch is kept.
    #[test]
    fn update_view_switch_coming_in_raises_the_setting_to_the_line() {
        assert_eq!(view_switch(0.0, -0.5, true), (CLOSE_VIEW_ZOOM, true, false));
        assert_eq!(view_switch(0.0, 0.2, true), (CLOSE_VIEW_ZOOM, true, false));
        assert_eq!(view_switch(0.0, 0.9, true), (0.9, true, false));
    }

    /// `UpdateViewSwitch`: under the line with the flag set and the setting at -1, or the flag clear and the setting at or
    /// over the line, the setting is left as it is and the flag set.
    #[test]
    fn update_view_switch_under_the_line_otherwise_leaves_the_setting() {
        assert_eq!(view_switch(0.0, -1.0, true), (-1.0, true, false));
        assert_eq!(view_switch(0.0, CLOSE_VIEW_ZOOM, false), (CLOSE_VIEW_ZOOM, true, false));
        assert_eq!(view_switch(0.0, 0.8, false), (0.8, true, false));
    }

    /// `UpdateViewSwitch` (0x0076FC98-0x0076FCB5): the flag is whether the eased zoom is under the line, and
    /// `SetPitchLockForView` copies it into the mouse's pitch lock.
    #[test]
    fn update_view_switch_locks_the_pitch_by_the_flag() {
        let mut cam = Camera {
            zoom: 0.9,
            setting: 0.9,
            tactical_view: true,
            pitch_lock: true,
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.0);
        assert_eq!((cam.tactical_view, cam.pitch_lock), (false, false));

        let mut cam = Camera {
            zoom: -1.0,
            setting: -1.0,
            tactical_view: true,
            pitch_lock: false,
            pitch_kept: None,
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.0);
        assert_eq!((cam.tactical_view, cam.pitch_lock), (true, true));
    }

    /// `UpdateViewSwitch` calls `UpdatePitch` (0x0076FCC2) before the base update's zoom input: the frame whose input
    /// blocks the tactical view (`OnZoomChanged` setting +0x9E) still eases the close pitch toward `RESET_PITCH`; the next
    /// frame, reading the flag set, eases it toward `TACTICAL_PITCH`.
    #[test]
    fn update_view_switch_steps_the_pitch_before_the_input_blocks_the_view() {
        let mut cam = Camera {
            close_pitch: 60.0,
            pitch_kept: None,
            zoom_blocked: true,
            ..tactical_zoom()
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert!(cam.view_blocked);
        let first = cam.close_pitch;
        assert!(first > 60.0 && first < RESET_PITCH, "{first}");
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert!(cam.close_pitch < first, "{}", cam.close_pitch);
    }

    /// The base update's pending zoom (0x007EEB70): the way is asked afresh each frame and it ends only past an end of the
    /// range. SetZoomLevel(0), the one call in the scripts, gives -1 and ends there; a value inside the range is hovered about
    /// and never ends.
    #[test]
    fn a_scripts_zoom_stops_only_at_an_end() {
        let (mut setting, mut pending) = (1.0, Some(-1.0));
        let mut frames = 0;
        while let Some(p) = pending {
            (setting, pending) = pending_zoom(setting, p, 0.1);
            frames += 1;
            assert!(frames < 100);
        }
        assert_eq!(setting, -1.0);
        assert_eq!(pending_zoom(0.95, 1.0, 0.1), (1.0, None));
        let (mut setting, mut pending) = (0.5, Some(0.0));
        for _ in 0..100 {
            (setting, pending) = pending_zoom(setting, pending.unwrap(), 0.1);
            assert!(pending.is_some());
            assert!(setting.abs() <= 0.5 + 1e-3);
        }
        assert!(setting.abs() < 0.11);
    }

    /// `UpdatePitch` (0x0076F1B0): out, the kept pitch to 45 over the band; at the far end 45 with the kept one cleared; in,
    /// lerp(45, 85, s), which the close view takes on at 75.
    #[test]
    fn the_pitch_through_the_band() {
        let pitch = |z: f32, kept: Option<f32>| {
            let mut game = Camera {
                zoom: z,
                pitch_kept: kept,
                pitch: 60f32.to_radians(),
                ..Camera::default()
            };
            game.update_pitch(z, 0.0);
            (game.pitch.to_degrees(), game.pitch_kept)
        };
        // Close: the player's.
        assert!((pitch(0.8, None).0 - 60.0).abs() < 1e-3);
        // Out, half through the band (z = -0.25).
        assert!((pitch(-0.25, Some(60.0)).0 - 52.5).abs() < 1e-3);
        // Far end.
        let (far, kept) = pitch(-1.0, Some(60.0));
        assert!((far - 45.0).abs() < 1e-3);
        assert_eq!(kept, None);
        // In: s = 0.5 gives 65, just under the close view about 75.
        assert!((pitch(0.0, None).0 - 65.0).abs() < 1e-3);
        assert!((pitch(0.4999, None).0 - 75.0).abs() < 1e-2);
        // The frame that crosses into the close view still blends, from the zoom after its ease (vanilla's 75.0 at rest).
        let mut game = Camera {
            zoom: 0.5,
            ..Camera::default()
        };
        game.update_pitch(0.37, 0.0);
        assert!((game.pitch.to_degrees() - 75.0).abs() < 1e-3);
    }

    /// A camera with every field `UpdatePitch` touches set apart from its default.
    fn pitched() -> Camera {
        Camera {
            zoom: 0.8,
            pitch: 1.0,
            far_pitch: 0.7,
            pitch_kept: Some(60.0),
            close_pitch: 50.0,
            pitch_lock: true,
            ..Camera::default()
        }
    }

    /// `UpdatePitch` (0x0076F1C3..0x0076F1FF): at or above `s_closeViewZoom` it writes only the rig's pitch limits; the
    /// pitch, the far pitch, the kept pitch, the close pitch and the lock stay.
    #[test]
    fn update_pitch_0x0076f1b0_leaves_the_close_view_alone() {
        for was in [CLOSE_VIEW_ZOOM, 0.9, 1.0] {
            let mut cam = pitched();
            cam.update_pitch(was, 0.1);
            assert_eq!(
                (
                    cam.pitch,
                    cam.far_pitch,
                    cam.pitch_kept,
                    cam.close_pitch,
                    cam.pitch_lock
                ),
                (1.0, 0.7, Some(60.0), 50.0, true),
                "was {was}"
            );
        }
    }

    /// `UpdatePitch` (0x0076F239..0x0076F26C): under 0.5 and above -1 with a pitch kept, `SetPitch` of
    /// (1 - t) kept + 45 t degrees, t `GetViewBlend(true)` of the zoom the controller read (before the ease), which is
    /// both the pitch and the far pitch.
    #[test]
    fn update_pitch_0x0076f1b0_blends_the_kept_pitch_to_the_tactical_one() {
        for (was, want) in [(-0.25, 52.5), (0.2, 57.0), (-0.999, 45.01)] {
            let mut cam = Camera { zoom: 0.4, ..pitched() };
            cam.update_pitch(was, 0.1);
            assert!(
                (cam.pitch - degrees_to_radians(want)).abs() < 1e-5,
                "was {was}: {}",
                cam.pitch
            );
            assert_eq!(cam.far_pitch, cam.pitch, "was {was}");
        }
    }

    /// `UpdatePitch` (0x0076F225): the kept branch clears the mouse's pitch lock and keeps the kept pitch and the close
    /// pitch.
    #[test]
    fn update_pitch_0x0076f1b0_the_kept_branch_lets_the_lock_go() {
        let mut cam = pitched();
        cam.update_pitch(0.0, 0.1);
        assert!(!cam.pitch_lock);
        assert_eq!(cam.pitch_kept, Some(60.0));
        assert_eq!(cam.close_pitch, 50.0);
    }

    /// `GetViewBlend(true)` (0x0076EB40..0x0076EB86): 1 - |z + 1| / 1.5 under 0.5; 0 at or above it and for a NaN.
    #[test]
    fn get_view_blend_0x0076eab0_is_one_less_the_way_from_the_end_over_the_band() {
        for z in [CLOSE_VIEW_ZOOM, 0.8, 1.0, f32::NAN] {
            assert_eq!(get_view_blend(z), 0.0, "z {z}");
        }
        assert_eq!(get_view_blend(-1.0), 1.0);
        for (z, want) in [(-0.25, 0.5), (0.2, 0.2), (0.0, 1.0 / 3.0)] {
            assert!((get_view_blend(z) - want).abs() < 1e-6, "z {z}: {}", get_view_blend(z));
        }
    }

    /// `UpdatePitch` (0x0076F278..0x0076F370): at the far end, with no pitch kept, or for a NaN zoom, the kept pitch is
    /// cleared and `SetPitch(45)` makes the far pitch 45.
    #[test]
    fn update_pitch_0x0076f1b0_otherwise_clears_the_kept_pitch_and_sets_45() {
        for (was, kept) in [(-1.0, Some(60.0)), (0.0, None), (f32::NAN, Some(60.0))] {
            let mut cam = Camera {
                pitch_kept: kept,
                ..pitched()
            };
            cam.update_pitch(was, 0.1);
            assert_eq!(cam.pitch_kept, None, "was {was}");
            assert_eq!(cam.far_pitch, degrees_to_radians(TACTICAL_PITCH), "was {was}");
        }
    }

    /// `UpdatePitch` (0x0076F278..0x0076F333): the close pitch eases toward `s_closeViewPitchDegrees`, or toward
    /// `s_tacticalPitchDegrees` while the tactical view is blocked, by min(gap / 0.1 x dt, gap): never past the goal.
    #[test]
    fn update_pitch_0x0076f1b0_eases_the_close_pitch_to_its_goal() {
        let eased = |close: f32, blocked: bool, dt: f32| {
            let mut cam = Camera {
                zoom: -1.0,
                pitch_kept: None,
                close_pitch: close,
                view_blocked: blocked,
                ..Camera::default()
            };
            cam.update_pitch(-1.0, dt);
            cam.close_pitch
        };
        let step = |gap: f32, dt: f32| gap / CLOSE_PITCH_EASE * dt;
        assert!((eased(45.0, false, 0.01) - (45.0 + step(40.0, 0.01))).abs() < 1e-4);
        assert!((eased(RESET_PITCH, true, 0.01) - (RESET_PITCH - step(40.0, 0.01))).abs() < 1e-4);
        assert_eq!(eased(45.0, false, 1.0), RESET_PITCH);
        assert_eq!(eased(RESET_PITCH, true, 1.0), TACTICAL_PITCH);
    }

    /// `UpdatePitch` (0x0076F2EC..0x0076F337): a gap under 1e-6 puts the close pitch at its goal, whatever the step.
    #[test]
    fn update_pitch_0x0076f1b0_a_close_pitch_at_its_goal_stays() {
        for (close, blocked) in [(RESET_PITCH, false), (TACTICAL_PITCH, true)] {
            for dt in [0.0, 0.01, 1.0] {
                let mut cam = Camera {
                    pitch_kept: None,
                    close_pitch: close,
                    view_blocked: blocked,
                    ..Camera::default()
                };
                cam.update_pitch(-1.0, dt);
                assert_eq!(cam.close_pitch, close, "dt {dt}");
            }
        }
    }

    /// `UpdatePitch` (0x0076F310..0x0076F333): above its goal the close pitch steps down, below it up.
    #[test]
    fn update_pitch_0x0076f1b0_eases_down_from_above_and_up_from_below() {
        let eased = |close: f32| {
            let mut cam = Camera {
                pitch_kept: None,
                close_pitch: close,
                ..Camera::default()
            };
            cam.update_pitch(-1.0, 0.01);
            cam.close_pitch
        };
        assert!((eased(100.0) - (100.0 - 15.0 / CLOSE_PITCH_EASE * 0.01)).abs() < 1e-4);
        assert!((eased(50.0) - (50.0 + 35.0 / CLOSE_PITCH_EASE * 0.01)).abs() < 1e-4);
    }

    /// `UpdatePitch` (0x0076F351) hands the close pitch to the orbit's +0x20, whose mode-1 blend shows
    /// 45 + (close - 45) s by the scene's zoom after the ease, not the zoom the controller read.
    #[test]
    fn update_pitch_0x0076f1b0_the_orbit_blends_45_to_the_close_pitch() {
        let mut cam = Camera {
            zoom: 0.0,
            pitch_kept: None,
            close_pitch: RESET_PITCH,
            ..Camera::default()
        };
        cam.update_pitch(-1.0, 0.1);
        let want = TACTICAL_PITCH + (RESET_PITCH - TACTICAL_PITCH) * 0.5;
        assert!((cam.pitch - degrees_to_radians(want)).abs() < 1e-5, "{}", cam.pitch);
    }

    /// `UpdatePitch` (0x0076F209): the kept branch is strictly above -1; a kept pitch at the end is cleared, the lock
    /// left, and just above it the kept pitch stays.
    #[test]
    fn update_pitch_0x0076f1b0_the_kept_branch_is_strictly_above_the_end() {
        let mut end = pitched();
        end.update_pitch(-1.0, 0.1);
        assert_eq!(end.pitch_kept, None);
        assert!(end.pitch_lock);
        let mut above = pitched();
        above.update_pitch(-0.999, 0.1);
        assert_eq!(above.pitch_kept, Some(60.0));
        assert!(!above.pitch_lock);
    }

    /// The orbit's zoom ease (0x006C2DB5): it reaches the setting, and doesn't overshoot.
    #[test]
    fn the_zoom_eases_to_the_setting() {
        for dt in [1.0 / 30.0, 1.0 / 144.0] {
            let (mut zoom, mut speed) = (1.0, 0.0);
            for _ in 0..1000 {
                let was = zoom;
                ease_zoom(&mut zoom, &mut speed, -1.0, dt);
                assert!(zoom <= was && zoom >= -1.0);
            }
            assert_eq!(zoom, -1.0);
            assert_eq!(speed, 0.0);
        }
    }

    /// `FrameUpdate` (0x005D7560): game mode 5 (0x005D7730) and game mode 4 (0x005D773C) both jump to the `FLDZ` at
    /// 0x005D775D, before the orbit is asked for: the camera's float is 0 with an orbit at any zoom and with none.
    #[test]
    fn a_cutscene_or_a_conversation_gives_the_camera_zero() {
        for mode in [crate::gui::GameMode::Cutscene, crate::gui::GameMode::Dialog] {
            for orbit_zoom in [None, Some(0.0), Some(0.25), Some(1.0)] {
                assert_eq!(
                    super::frame_update_split_blend(mode, orbit_zoom),
                    Some(0.0),
                    "{mode:?} {orbit_zoom:?}"
                );
            }
        }
    }

    /// `FrameUpdate` (0x005D774C to 0x005D7751): in every other mode, with an orbit on the rig (`HasOrbit` 0x006C3260), the
    /// float is 1 less the rig's eased zoom (+0x24): 1 at the tactical end, 0 at the close one.
    #[test]
    fn an_orbit_gives_the_camera_one_less_its_zoom() {
        use crate::gui::GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(super::frame_update_split_blend(mode, Some(0.0)), Some(1.0), "{mode:?}");
            assert_eq!(super::frame_update_split_blend(mode, Some(1.0)), Some(0.0), "{mode:?}");
            assert_eq!(
                super::frame_update_split_blend(mode, Some(0.25)),
                Some(0.75),
                "{mode:?}"
            );
        }
    }

    /// `FrameUpdate` (0x005D774A): outside a cutscene and a conversation, a rig with no orbit jumps over the camera's slot
    /// 0x24, so the camera is given nothing.
    #[test]
    fn no_orbit_gives_the_camera_nothing() {
        use crate::gui::GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(super::frame_update_split_blend(mode, None), None, "{mode:?}");
        }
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

    #[test]
    fn a_mickey_turns_the_camera_0_006_radians_at_any_frame_rate() {
        for dt in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            for frames in [1, 7, 30] {
                let a = turned(60.0, frames, dt);
                assert!((a - 0.36).abs() < 1e-3, "{a} at dt {dt}, {frames} frames");
            }
        }
    }

    /// The tactical view's party height (0x00770030): a member high above takes it up to its height less 3.54 m, never under
    /// the members' mean; no members, none.
    #[test]
    fn the_party_height_is_the_highest_less_the_margin_never_under_the_mean() {
        let ground = [(Vec3::new(0.0, 0.0, 0.0), true), (Vec3::new(2.0, 0.0, 0.0), false)];
        assert_eq!(party_height(&ground), Some(0.0));
        let ledge = [(Vec3::ZERO, true), (Vec3::new(2.0, 0.0, 10.0), false)];
        assert!((party_height(&ledge).unwrap() - (10.0 - 3.5355)).abs() < 1e-3);
        let step = [(Vec3::ZERO, true), (Vec3::new(2.0, 0.0, 2.0), false)];
        assert_eq!(party_height(&step), Some(1.0));
        assert_eq!(party_height(&[]), None);
    }

    /// One member standing at height `z`.
    fn at_height(z: f32) -> (Vec3, bool) {
        (Vec3::new(0.0, 0.0, z), true)
    }

    /// `EaseTacticalHeight` 0x00770030 (0x0077003E, 0x00770051): with no member the party height stays as it was.
    #[test]
    fn ease_tactical_height_0x00770030_no_member_leaves_the_height() {
        let mut game = Camera {
            party_z: Some(2.0),
            ..Camera::default()
        };
        game.step_party_height(&[], FRAME);
        assert_eq!(game.party_z, Some(2.0));
    }

    /// `EaseTacticalHeight` (0x00770068..0x007700D5): the highest member wherever it stands in the list, and the mean of
    /// all of them.
    #[test]
    fn ease_tactical_height_0x00770030_takes_the_highest_member_and_the_mean() {
        let high_in_the_middle = [at_height(1.0), at_height(9.0), at_height(4.0)];
        assert_eq!(party_height(&high_in_the_middle), Some(9.0 - PARTY_MARGIN));
        // The highest less the margin under the mean: the mean, (0 + 0 + 3) / 3.
        let low = [at_height(0.0), at_height(0.0), at_height(3.0)];
        assert_eq!(party_height(&low), Some(1.0));
    }

    /// `EaseTacticalHeight` (0x007700F3..0x0077013E): the margin is 20 cos 45 less 0.75 of it, above 0.
    #[test]
    fn ease_tactical_height_0x00770030_the_margin_is_a_quarter_of_20_cos_45() {
        let far = 20.0 * 45.0_f32.to_radians().cos();
        assert!((PARTY_MARGIN - (far - 0.75 * far)).abs() < 1e-5);
        // Above 0, so the clamp to 0 (0x0077012F) leaves it.
        assert!(far - 0.75 * far > 0.0);
        assert_eq!(
            party_height(&[at_height(0.0), at_height(10.0)]),
            Some(10.0 - PARTY_MARGIN)
        );
    }

    /// `EaseTacticalHeight` (0x00770150..0x00770167): the goal is never under the members' mean.
    #[test]
    fn ease_tactical_height_0x00770030_the_goal_is_never_under_the_mean() {
        // One member: the mean is its height, above its height less the margin.
        assert_eq!(party_height(&[at_height(5.0)]), Some(5.0));
        let pair = [at_height(0.0), at_height(2.0)];
        assert_eq!(party_height(&pair), Some(1.0));
    }

    /// `EaseTacticalHeight` (0x007701BC..0x007701CB): a height within `PARTY_SNAP` of the goal is put exactly on it, however
    /// short the step.
    #[test]
    fn ease_tactical_height_0x00770030_a_height_within_the_least_gap_is_put_on_the_goal() {
        let near = 1.0 - PARTY_SNAP / 2.0;
        assert!((1.0 - near).abs() < PARTY_SNAP);
        let mut game = Camera {
            party_z: Some(near),
            ..Camera::default()
        };
        game.step_party_height(&[at_height(1.0)], FRAME);
        assert_eq!(game.party_z, Some(1.0));
    }

    /// `EaseTacticalHeight` (0x007701D8..0x007701EF): the height moves by |gap| / `PARTY_EASE` x dt, and a step longer than
    /// the gap lands on the goal.
    #[test]
    fn ease_tactical_height_0x00770030_eases_by_the_gap_over_its_time_never_past_it() {
        let step = |dt: f32| {
            let mut game = Camera {
                party_z: Some(0.0),
                ..Camera::default()
            };
            game.step_party_height(&[at_height(3.0)], dt);
            game.party_z
        };
        assert_eq!(step(FRAME), Some(3.0 / PARTY_EASE * FRAME));
        assert_eq!(step(1.0), Some(3.0));
    }

    /// `EaseTacticalHeight` (0x007701F3..0x0077021A): above the goal the step goes down.
    #[test]
    fn ease_tactical_height_0x00770030_a_height_above_the_goal_steps_down() {
        let mut game = Camera {
            party_z: Some(6.0),
            ..Camera::default()
        };
        game.step_party_height(&[at_height(3.0)], FRAME);
        assert_eq!(game.party_z, Some(6.0 - 3.0 / PARTY_EASE * FRAME));
    }

    fn tactical_view(at: Vec3) -> View {
        View {
            at,
            height: TACTICAL_HEIGHT,
            radius: FAR_RADIUS,
            pitch: TACTICAL_PITCH.to_radians(),
            yaw: 0.0,
            fov: FOV_TACTICAL.to_radians(),
            near: AREA_NEAR,
            size: [1600.0, 900.0],
            focus_z: at.z,
            space: MEMBER_SPACE,
        }
    }

    fn tactical_camera() -> Camera {
        Camera {
            zoom: -1.0,
            setting: -1.0,
            ..Camera::default()
        }
    }

    /// A view straight down the tactical camera's yaw from 20 m: the creature at the origin is on the screen, a point 60 m
    /// off is not; with no member on the screen the pan is pulled back toward the party, faster each frame (#336).
    #[test]
    fn the_tactical_pan_comes_back_to_the_party() {
        let view = tactical_view(Vec3::ZERO);
        let party = [(Vec3::ZERO, true)];
        assert!(view.party_in_view(Vec2::ZERO, None, &party, &[MEMBER_SPACE]));
        assert!(!view.party_in_view(OFF_SCREEN, None, &party, &[MEMBER_SPACE]));
        let watched = Watched {
            members: party.to_vec(),
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, 60.0);
        let mut last = game.pan.length();
        for _ in 0..30 {
            game.focus = Some(game.pan.extend(0.0));
            tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
            assert!(game.pan.length() < last);
            last = game.pan.length();
        }
        // A pan that would leave every member off the screen is not kept.
        let mut game = tactical_camera();
        game.focus = Some(Vec3::ZERO);
        game.pan_wanted = Some(Vec2::new(0.0, 80.0));
        tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::ZERO);
    }

    /// `PanClearsLevel` (0x0076F420, #336): a pan is kept only where the camera, moved by it, is clear of the level; the
    /// sphere is asked where the camera now is, moved by the pan's change. Into a wall the frame's pan is given up.
    #[test]
    fn a_pan_into_the_level_is_not_kept() {
        /// Solid wherever y is past `from`.
        struct Cliff {
            from: f32,
            asked: std::cell::Cell<Option<Vec3>>,
        }
        impl Sweeps for Cliff {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                None
            }
            fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
                true
            }
            fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
                assert_eq!((radius, mask), (CLEAR_RADIUS, PULL_MASK));
                self.asked.set(Some(at));
                at.y < self.from
            }
        }
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched {
            members: vec![(Vec3::ZERO, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        };
        let cliff = Cliff {
            from: 5.0,
            asked: std::cell::Cell::new(None),
        };
        let pan = |wanted: Vec2| {
            let mut game = tactical_camera();
            game.focus = Some(Vec3::ZERO);
            game.placed = Some(Vec3::new(0.0, -10.0, 20.0));
            game.pan_wanted = Some(wanted);
            tactical_step(&mut game, &view, &watched, Some(&cliff), 1.0 / 30.0);
            game.pan
        };
        assert_eq!(pan(Vec2::new(0.0, 3.0)), Vec2::new(0.0, 3.0));
        assert_eq!(cliff.asked.get(), Some(Vec3::new(0.0, -7.0, 20.0)));
        // Moved 16 m the camera is at y 6, in the cliff: the pan stays where it was.
        assert_eq!(pan(Vec2::new(0.0, 16.0)), Vec2::new(0.0, 0.0));
    }

    /// Fixture: the cursor's pixel in a pan's frame.
    const PAN_CURSOR: [i32; 2] = [7, 8];

    /// A tactical step asking the pan from `held` to `wanted`, the camera last placed at (0, -10, 20), a grab running and
    /// the cursor at `PAN_CURSOR`, in a level of rooms or not: the camera after it.
    fn panned(scene: Option<&dyn Sweeps>, room_level: bool, held: Vec2, wanted: Vec2) -> Camera {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched {
            members: vec![(Vec3::ZERO, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        };
        let mut game = Camera {
            focus: Some(Vec3::ZERO),
            placed: Some(Vec3::new(0.0, -10.0, 20.0)),
            pan: held,
            pan_wanted: Some(wanted),
            grab: Some(([0, 0], held)),
            pan_cursor: PAN_CURSOR,
            room_level,
            ..tactical_camera()
        };
        tactical_step(&mut game, &view, &watched, scene, 1.0 / 30.0);
        game
    }

    /// `PanClearsLevel` (0x0076F433..0x0076F435): in a level of rooms the pan clears with no sphere asked, even where the
    /// scene would meet it.
    #[test]
    fn pan_clears_level_0x0076f420_a_level_of_rooms_clears() {
        let scene = Probe::new(false, false);
        let game = panned(Some(&scene), true, Vec2::ZERO, Vec2::new(0.0, 3.0));
        assert_eq!(game.pan, Vec2::new(0.0, 3.0));
        assert!(scene.spheres.borrow().is_empty());
    }

    /// `PanClearsLevel` (0x0076F441..0x0076F457): the sphere is at the camera's last place (+0x70) moved by the asked pan
    /// less the pan as it stands (`GetFocusOffset` 0x0076EBB0), at the camera's height.
    #[test]
    fn pan_clears_level_0x0076f420_asks_at_the_camera_moved_by_the_pans_change() {
        let scene = Probe::new(true, true);
        let game = panned(Some(&scene), false, Vec2::new(1.0, 0.0), Vec2::new(2.0, 3.0));
        assert_eq!(game.pan, Vec2::new(2.0, 3.0));
        assert_eq!(scene.spheres.borrow()[0].0, Vec3::new(1.0, -7.0, 20.0));
    }

    /// `PanClearsLevel` asks the narrow `IsSphereClear` (wide false, 0x0076F451): one 0.25 m sphere under 0x1024.
    #[test]
    fn pan_clears_level_0x0076f420_asks_the_narrow_sphere() {
        let scene = Probe::new(true, true);
        panned(Some(&scene), false, Vec2::ZERO, Vec2::new(0.0, 3.0));
        let spheres = scene.spheres.borrow();
        assert_eq!(spheres.len(), 1);
        assert_eq!((spheres[0].1, spheres[0].2), (PULL_RADIUS, PULL_MASK));
        assert_eq!(CLEAR_RADIUS, 0.25);
    }

    /// `PlayerPan` (0x007703F0) on `PanClearsLevel`'s answer: a moved camera that meets the level keeps the pan as it was
    /// and anchors the grab again at the cursor (0x0077075A); one that clears takes the pan and keeps the grab.
    #[test]
    fn pan_clears_level_0x0076f420_a_met_pan_is_dropped_with_its_grab() {
        let held = Vec2::new(1.0, 0.0);
        let met = panned(Some(&Probe::new(false, true)), false, held, Vec2::new(1.0, 3.0));
        assert_eq!(met.pan, held);
        assert_eq!(met.grab, Some((PAN_CURSOR, held)));
        let clear = panned(Some(&Probe::new(true, true)), false, held, Vec2::new(1.0, 3.0));
        assert_eq!(clear.pan, Vec2::new(1.0, 3.0));
        assert_eq!(clear.grab, Some(([0, 0], held)));
    }

    /// `IsSphereClear` (0x006C28CA) with no world answers clear: the pan is kept.
    #[test]
    fn pan_clears_level_0x0076f420_no_world_clears() {
        let game = panned(None, false, Vec2::ZERO, Vec2::new(0.0, 3.0));
        assert_eq!(game.pan, Vec2::new(0.0, 3.0));
    }

    /// Fixture: the ground under a pixel, an eighth of a metre a pixel, y down the screen being -y on the ground.
    fn ground_of(p: [i32; 2]) -> Option<Vec2> {
        Some(Vec2::new(p[0] as f32 * 0.125, -(p[1] as f32) * 0.125))
    }

    /// `PlayerPan` 0x007703F0 (0x00770497..0x0077049C): with the mouse still the asked pan is the pan, and the grab
    /// (anchored or not) is left as it was.
    #[test]
    fn player_pan_0x007703f0_a_still_mouse_leaves_the_drag() {
        let anchored = Some(([50, 50], Vec2::new(1.0, 1.0)));
        for grab in [None, anchored] {
            let mut game = Camera {
                pan: PAN_HELD,
                grab,
                ..tactical_camera()
            };
            game.player_pan_drag([60, 40], [0, 0], ground_of);
            assert_eq!(game.pan_wanted, Some(PAN_HELD));
            assert_eq!(game.grab, grab);
        }
    }

    /// `PlayerPan` (0x007704AC..0x0077052C): the arrows move the pan by each axis times 20 m/s (0x00C0E020) times the
    /// frame, x along the camera's flat right and y along its flat forward; a diagonal is not normalised.
    #[test]
    fn player_pan_0x007703f0_the_arrows_pan_each_axis_at_the_pan_speed() {
        let dt = 0.25;
        let step = PAN_SPEED * dt;
        let asked = |way: [f32; 2]| {
            let mut game = Camera {
                pan: PAN_HELD,
                ..tactical_camera()
            };
            game.player_pan_arrows(way, dt);
            game.pan_wanted.unwrap() - PAN_HELD
        };
        // The yaw 0: the camera looks along -x, its right is +y.
        assert_eq!(asked([1.0, 0.0]), Vec2::new(0.0, step));
        assert_eq!(asked([0.0, 1.0]), Vec2::new(-step, 0.0));
        assert_eq!(asked([-1.0, -1.0]), Vec2::new(step, -step));
        assert_eq!(asked([1.0, 1.0]), Vec2::new(-step, step));
        assert_eq!(PAN_SPEED, 20.0);
    }

    /// `PlayerPan` (0x007704AC..0x0077052F, 0x0077073B): an arrows' pan during a grab leaves the anchor and the drag; kept,
    /// its move is the pan's own, which the grab holds.
    #[test]
    fn player_pan_0x007703f0_the_arrows_leave_a_grab_and_move_its_pan() {
        let view = tactical_view(Vec3::ZERO);
        let (held, from) = (Vec2::new(1.0, 0.0), Vec2::new(0.5, 0.0));
        let mut game = Camera {
            focus: Some(Vec3::ZERO),
            pan: held,
            grab: Some((GRAB_PIXEL, from)),
            ..tactical_camera()
        };
        let dt = 0.125;
        game.player_pan_arrows([1.0, 0.0], dt);
        assert_eq!(game.grab, Some((GRAB_PIXEL, from)));
        tactical_step(&mut game, &view, &alone(), None, dt);
        let by = Vec2::new(0.0, PAN_SPEED * dt);
        assert_eq!(game.pan, held + by);
        assert_eq!(game.grab, Some((GRAB_PIXEL, from + by)));
    }

    /// `PlayerPan` (0x007705A1..0x007705D0): a grab not yet anchored is anchored at the cursor less the pan's input, the
    /// cursor plus the mouse's movement, on the pan as it stands, and its first frame already drags.
    #[test]
    fn player_pan_0x007703f0_anchors_a_new_grab_past_the_cursor_by_the_movement() {
        let cursor = [100, 100];
        let mut game = Camera {
            pan: PAN_HELD,
            ..tactical_camera()
        };
        game.player_pan_drag(cursor, [4, -2], ground_of);
        let anchor = [104, 98];
        assert_eq!(game.grab, Some((anchor, PAN_HELD)));
        let drag = ground_of(anchor).unwrap() - ground_of(cursor).unwrap();
        assert_eq!(drag, Vec2::new(0.5, 0.25));
        assert_eq!(game.pan_wanted, Some(PAN_HELD + drag));
    }

    /// `PlayerPan` (0x007705D6..0x007706B0): with a grab anchored, the drag is the ground under the anchor less the ground
    /// under the cursor, on the pan the grab holds, in place of the drag before; the anchor stays.
    #[test]
    fn player_pan_0x007703f0_drags_from_the_anchor_on_the_grabs_pan() {
        let from = Vec2::new(1.0, 1.0);
        let grab = Some(([50, 50], from));
        let mut game = Camera {
            pan: PAN_HELD,
            grab,
            ..tactical_camera()
        };
        game.player_pan_drag([58, 42], [1, 1], ground_of);
        assert_eq!(game.pan_wanted, Some(from + Vec2::new(-1.0, -1.0)));
        assert_eq!(game.grab, grab);
    }

    /// `PlayerPan` (0x0077072A..0x0077073B): a trial that passes both tests is stored, the drag and the pan: the focus
    /// offset is the dragged pan, and the grab keeps its anchor and the pan it holds.
    #[test]
    fn player_pan_0x007703f0_a_kept_drag_is_the_pan_and_the_grab_stays() {
        let view = tactical_view(Vec3::ZERO);
        let held = Vec2::new(1.0, 0.0);
        let mut game = Camera {
            focus: Some(Vec3::ZERO),
            pan: held,
            grab: Some(([50, 50], held)),
            ..tactical_camera()
        };
        game.player_pan_drag([58, 42], [1, 1], ground_of);
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.pan, Vec2::new(0.0, -1.0));
        assert_eq!(game.grab, Some(([50, 50], held)));
        assert_eq!(game.pan_wanted, None);
    }

    /// `PlayerPan` (0x007706CC..0x0077073B): the trial is the asked pan plus the creature's move since last frame
    /// (+0x80 less its place); kept, it is the pan, and the grab's pan moves with the creature.
    #[test]
    fn player_pan_0x007703f0_the_trial_takes_the_creatures_move() {
        let view = tactical_view(Vec3::ZERO);
        let held = Vec2::new(1.0, 0.0);
        let was = Vec2::new(0.5, 0.0);
        let mut game = Camera {
            focus: Some(Vec3::ZERO),
            pan: held,
            pan_wanted: Some(Vec2::new(1.0, 3.0)),
            grab: Some(([0, 0], held)),
            target_was: Some(was),
            ..tactical_camera()
        };
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.pan, Vec2::new(1.0, 3.0) + was);
        assert_eq!(game.grab, Some(([0, 0], held + was)));
    }

    /// `PlayerPan` (0x00770711..0x00770728): `PanClearsLevel` is asked only for a trial that shows the party; one that
    /// doesn't is refused with no sphere cast.
    #[test]
    fn player_pan_0x007703f0_asks_the_level_only_for_a_trial_that_shows_the_party() {
        let scene = Probe::new(true, true);
        let lost = panned(Some(&scene), false, Vec2::ZERO, Vec2::new(0.0, 200.0));
        assert_eq!(lost.pan, Vec2::ZERO);
        assert!(scene.spheres.borrow().is_empty());
        panned(Some(&scene), false, Vec2::ZERO, Vec2::new(0.0, 3.0));
        assert_eq!(scene.spheres.borrow().len(), 1);
    }

    /// A tactical step refusing a pan asked 200 m off (no member on the screen there), the pan `PAN_HELD`, the cursor at
    /// `PAN_CURSOR` and the creature moved half a metre since last frame: the camera after it.
    fn refused(grab: Option<([i32; 2], Vec2)>, pan_arrows: bool) -> Camera {
        let mut game = Camera {
            focus: Some(Vec3::ZERO),
            pan: PAN_HELD,
            pan_wanted: Some(Vec2::new(0.0, 200.0)),
            pan_arrows,
            pan_cursor: PAN_CURSOR,
            target_was: Some(Vec2::new(0.5, 0.0)),
            grab,
            ..tactical_camera()
        };
        tactical_step(&mut game, &tactical_view(Vec3::ZERO), &alone(), None, FRAME);
        game
    }

    /// `PlayerPan` (0x0077075A..0x007707B2): a refused trial, an arrows' as a drag's, drops the frame's pan and the
    /// creature's move, folds the drag into the pan (the focus offset as it was) and anchors the grab at the cursor as it
    /// is now, whether or not a grab ran.
    #[test]
    fn player_pan_0x007703f0_a_refused_pan_anchors_the_grab_at_the_cursor() {
        for grab in [None, Some(([1, 2], Vec2::ZERO))] {
            for arrows in [false, true] {
                let game = refused(grab, arrows);
                assert_eq!(game.pan, PAN_HELD);
                assert_eq!(game.grab, Some((PAN_CURSOR, PAN_HELD)));
            }
        }
    }

    /// `PlayerPan` (0x0077078F, then 0x007705A1..0x007706B0 the frame after): the anchor a refused pan left is a grab's, so
    /// the next drag measures from the refused frame's cursor on the folded pan, not from an anchor of its own.
    #[test]
    fn player_pan_0x007703f0_the_next_drag_is_from_the_refused_frames_cursor() {
        let mut game = refused(Some(([1, 2], Vec2::ZERO)), false);
        game.player_pan_drag([15, 16], [3, 3], ground_of);
        assert_eq!(game.grab, Some((PAN_CURSOR, PAN_HELD)));
        // 8 pixels each way from (7, 8): a metre of ground back in x, a metre up in y.
        assert_eq!(game.pan_wanted, Some(PAN_HELD + Vec2::new(-1.0, 1.0)));
    }

    /// `KeepInView` (0x00770BB0): with no hostile target on the screen a creature on the screen is followed (the pan stays),
    /// where the old rule brought the pan back only when it left the screen.
    #[test]
    fn the_view_follows_a_creature_on_the_screen() {
        let was = Vec2::new(-1.0, 0.0);
        let at = Vec3::ZERO;
        let view = tactical_view(at);
        let watched = Watched {
            members: vec![(at, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, 3.0);
        game.target_was = Some(was);
        game.focus = Some(Vec3::new(was.x + game.pan.x, was.y + game.pan.y, 0.0));
        tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::new(0.0, 3.0));
    }

    /// `SyncZoomToScene` 0x007EE980: `SetZoom` (0x006C2BF0) with no orbit writes the rig's zoom (+0x24, 0x006C2C0E) with
    /// `GetNormalizedZoom` (0x007EE7D0), (setting + 1) / 2, at once, from any zoom before.
    #[test]
    fn sync_zoom_to_scene_0x007ee980_sets_the_scene_to_the_normalized_setting() {
        for (zoom, setting) in [(0.5, -0.25), (-1.0, 1.0), (1.0, -1.0), (0.0, 0.5)] {
            let mut game = Camera {
                zoom,
                setting,
                ..Camera::default()
            };
            game.snap_zoom();
            assert_eq!(game.scene(), game.get_normalized_zoom());
            assert_eq!(game.scene(), (setting + 1.0) / 2.0);
        }
    }

    /// `SyncZoomToScene` 0x007EE980: the setting (+0x48) is only read (0x007EE7D0), never written.
    #[test]
    fn sync_zoom_to_scene_0x007ee980_leaves_the_setting() {
        let mut game = Camera {
            zoom: 0.75,
            setting: -0.5,
            ..Camera::default()
        };
        game.snap_zoom();
        assert_eq!(game.setting, -0.5);
    }

    /// `SyncZoomToScene` 0x007EE980: the zoom is written, not eased, and no ease is left running (the orbit's zoom speed
    /// starts at 0 when `StartOrbit` 0x006C4790 restarts it): the next ease toward the same setting stays put.
    #[test]
    fn sync_zoom_to_scene_0x007ee980_leaves_no_ease_running() {
        let mut game = Camera {
            zoom: 0.5,
            setting: -0.25,
            zoom_speed: 2.0,
            ..Camera::default()
        };
        game.snap_zoom();
        assert_eq!(game.zoom_speed, 0.0);
        let goal = game.setting;
        ease_zoom(&mut game.zoom, &mut game.zoom_speed, goal, 1.0 / 30.0);
        assert_eq!(game.zoom, -0.25);
        assert_eq!(game.zoom_speed, 0.0);
    }

    /// `SyncZoomToScene` 0x0076FD70 (0x0076FD9F): the creature's position is stored as the previous target's (+0x80), so
    /// the next tactical step sees no move. With a hostile target on the focus the view would hold against a move (the
    /// pan taking it up); after the sync the pan stays where it was, as with the previous target at the creature itself.
    #[test]
    fn sync_zoom_to_scene_0x0076fd70_the_next_step_sees_the_target_not_moved() {
        let at = Vec3::ZERO;
        let view = tactical_view(at);
        let watched = Watched {
            members: vec![(at, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![Vec3::new(-1.0, 0.0, 0.0)],
        };
        let step = |was: Vec2, sync: bool| {
            let mut game = tactical_camera();
            game.target_was = Some(was);
            game.focus = Some(was.extend(0.0));
            if sync {
                game.snap_zoom();
            }
            tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
            game.pan
        };
        let was = Vec2::new(-1.0, 0.0);
        // Unsynced, the move from `was` is taken up by the pan.
        assert_eq!(step(was, false), was);
        // Synced: as if the previous target were the creature's own position.
        assert_eq!(step(was, true), step(at.xy(), false));
        assert_eq!(step(was, true), Vec2::ZERO);
    }

    /// `KeepInView`: a hostile target near the screen's middle and the selected members inside the margins hold the view still
    /// as the creature moves; the target out toward the edge (past 33%) lets it follow again.
    #[test]
    fn a_hostile_target_in_the_centre_holds_the_view() {
        let was = Vec2::new(-1.0, 0.0);
        let view = tactical_view(Vec3::ZERO);
        let step = |target: Vec3| {
            let mut game = tactical_camera();
            game.target_was = Some(was);
            game.focus = Some(was.extend(0.0));
            let watched = Watched {
                members: vec![(Vec3::ZERO, true)],
                spaces: vec![MEMBER_SPACE],
                hostile_targets: vec![target],
            };
            tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
            game.pan
        };
        // On the focus: the pan takes up the move, the focus staying where it was.
        assert_eq!(step(Vec3::new(-1.0, 0.0, 0.0)), was);
        // Far along the camera's right, on the screen and outside the 33% margin: followed.
        assert_eq!(step(Vec3::new(-1.0, 8.5, 0.0)), Vec2::ZERO);
        assert!(view.on_screen(&view.camera(was), Vec3::new(-1.0, 8.5, 0.0), [0.0; 2]));
    }

    /// `KeepInView`: a creature off the screen, with another member still on it, does not pull the view: the pan takes up its
    /// move, capped at its distance from where the focus was.
    #[test]
    fn a_creature_off_the_screen_leaves_the_view_where_it_is() {
        let at = Vec3::new(0.0, 40.0, 0.0);
        let was = Vec2::new(0.0, 39.0);
        let view = tactical_view(at);
        let watched = Watched {
            members: vec![(at, true), (Vec3::ZERO, false)],
            spaces: vec![MEMBER_SPACE, MEMBER_SPACE],
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = Vec2::new(0.0, -39.0);
        game.target_was = Some(was);
        game.focus = Some(Vec3::ZERO);
        tactical_step(&mut game, &view, &watched, None, 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::new(0.0, -40.0));
    }

    /// A world whose active party is the hero and two followers `a` and `b`, made ACTIVE in that order.
    fn hero_and_two_followers() -> (crate::world::World, u32, u32, u32) {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, a, crate::game::party::membership::ACTIVE);
        crate::game::party::membership::set_follower_state(&mut w, b, crate::game::party::membership::ACTIVE);
        (w, hero, a, b)
    }

    /// `CollectActivePartyMembers` 0x00770E80: one entry for each active party member (+0x234), in the party's order,
    /// which a leader set by `SetPartyLeader` heads.
    #[test]
    fn collect_active_party_members_0x00770e80_in_the_partys_order() {
        let (mut w, hero, a, b) = hero_and_two_followers();
        let ids = |w: &crate::world::World| -> Vec<u32> {
            collect_active_party_members(w).into_iter().map(|(m, _)| m).collect()
        };
        assert_eq!(ids(&w), vec![hero, a, b]);
        crate::game::party::membership::set_leader(&mut w, b);
        assert_eq!(ids(&w), vec![b, hero, a]);
    }

    /// `CollectActivePartyMembers` 0x00770E80 (0x00770F1C): an active id that names no creature (`GetCreatureById`
    /// null) is skipped, the others kept in their order.
    #[test]
    fn collect_active_party_members_0x00770e80_skips_what_is_not_a_creature() {
        use crate::world::state::object::ObjectType;
        let (mut w, hero, a, b) = hero_and_two_followers();
        let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        w.get_mut(p)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::ACTIVE);
        w.party_state.joined.insert(1, p);
        assert!(crate::game::party::membership::members_in_order(&w).contains(&p));
        let ids: Vec<u32> = collect_active_party_members(&w).into_iter().map(|(m, _)| m).collect();
        assert_eq!(ids, vec![hero, a, b]);
    }

    /// `CollectActivePartyMembers` 0x00770E80 (0x00770F54..0x00770F62): each entry says whether the selection (+0x184)
    /// holds it, whatever its place in the selection.
    #[test]
    fn collect_active_party_members_0x00770e80_marks_the_selected() {
        let (mut w, hero, a, b) = hero_and_two_followers();
        w.party_state.selection = vec![b, hero];
        assert_eq!(
            collect_active_party_members(&w),
            vec![(hero, true), (a, false), (b, true)]
        );
        w.party_state.selection = vec![];
        assert!(collect_active_party_members(&w).iter().all(|&(_, s)| !s));
    }

    /// `CollectActivePartyMembers` 0x00770E80: no party (`GetParty` null, 0x00770EC6) gives an empty list, whoever is
    /// active.
    #[test]
    fn collect_active_party_members_0x00770e80_empty_without_a_party() {
        let (mut w, _, _, _) = hero_and_two_followers();
        assert_eq!(collect_active_party_members(&w).len(), 3);
        let party = w.party();
        w.destroy(party);
        assert!(crate::game::party::membership::get_party(&w).is_none());
        assert!(collect_active_party_members(&w).is_empty());
    }

    /// `CollectActivePartyMembers` 0x00770E80: a party whose active list is empty (size 0, 0x00770EE5) gives an empty
    /// list.
    #[test]
    fn collect_active_party_members_0x00770e80_empty_with_no_active_member() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::UNAVAILABLE);
        assert!(crate::game::party::membership::get_party(&w).is_some());
        assert!(collect_active_party_members(&w).is_empty());
    }

    /// A tactical step with no pan asked, the creature alone at the origin and in sight, the last focus at (1, 0) and the
    /// creature not moved: `KeepInView` (0x00770BB0) runs on `game`.
    fn keep_in_view_step(game: Camera) -> Camera {
        let mut game = Camera {
            focus: Some(Vec3::new(1.0, 0.0, 0.0)),
            target_was: Some(Vec2::ZERO),
            ..game
        };
        tactical_step(&mut game, &tactical_view(Vec3::ZERO), &alone(), None, FRAME);
        game
    }

    /// `KeepInView` 0x00770BB0 (0x00770BE6..0x00770C21): a grab is ended, its drag folded into the pan: the focus offset
    /// is what it was and the grab is none.
    #[test]
    fn keep_in_view_0x00770bb0_ends_a_grab() {
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(1.0, 0.0),
            grab: Some((GRAB_PIXEL, Vec2::new(0.5, 0.0))),
            ..tactical_camera()
        });
        assert_eq!(game.grab, None);
        assert_eq!(game.pan, Vec2::new(1.0, 0.0));
    }

    /// `KeepInView` 0x00770BB0 (0x00770BF7 before 0x00770E02): the cut measures the pan with the ended grab's drag folded
    /// in: a held pan of nothing under a 3 m drag is cut to the 1 m way.
    #[test]
    fn keep_in_view_0x00770bb0_the_cut_measures_the_folded_drag() {
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(3.0, 0.0),
            grab: Some((GRAB_PIXEL, Vec2::ZERO)),
            ..tactical_camera()
        });
        assert_eq!(game.grab, None);
        assert_eq!(game.pan, Vec2::new(1.0, 0.0));
    }

    /// `KeepInView` 0x00770BB0 runs only with the party in sight (`TacticalStep` after `PartyInView`): out of it a grab and
    /// its anchor stay, and the next drag goes on from that anchor.
    #[test]
    fn keep_in_view_0x00770bb0_out_of_sight_the_grab_stays() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = Camera {
            pan: OFF_SCREEN,
            grab: Some((GRAB_PIXEL, OFF_SCREEN)),
            focus: Some(OFF_SCREEN.extend(0.0)),
            ..tactical_camera()
        };
        assert!(!view.party_in_view(OFF_SCREEN, None, &alone().members, &alone().spaces));
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.grab.map(|g| g.0), Some(GRAB_PIXEL));
        game.player_pan_drag([5, 5], [1, 1], |p| Some(Vec2::new(p[0] as f32, p[1] as f32)));
        assert_eq!(game.grab.map(|g| g.0), Some(GRAB_PIXEL));
    }

    /// `IsPanDragging` 0x0076EF60 (0x0076EF7C): with the anchor at the no-drag point, no grab, the pan is not dragging.
    #[test]
    fn is_pan_dragging_0x0076ef60_no_grab_is_not_dragging() {
        assert!(!Camera::default().is_pan_dragging());
        assert!(
            !Camera {
                grab: None,
                ..tactical_camera()
            }
            .is_pan_dragging()
        );
    }

    /// `IsPanDragging` 0x0076EF60 (the JNZs at 0x0076EF6C, 0x0076EF7A): a grab anchored at any pixel is dragging, the
    /// window's corner and a held pan of nothing too.
    #[test]
    fn is_pan_dragging_0x0076ef60_an_anchored_grab_is_dragging() {
        for anchor in [GRAB_PIXEL, [0, 0], [0, 7], [7, 0]] {
            let game = Camera {
                grab: Some((anchor, Vec2::ZERO)),
                ..tactical_camera()
            };
            assert!(game.is_pan_dragging(), "anchor {anchor:?}");
        }
    }

    /// `IsPanDragging` 0x0076EF60 follows the anchor `PlayerPan` and `KeepInView` leave: a still mouse anchors nothing
    /// (0x00770497), a drag anchors the grab (0x007705BD..0x007705D0), and `KeepInView` puts the anchor back to the no-drag
    /// point (0x00770BFE..0x00770C21).
    #[test]
    fn is_pan_dragging_0x0076ef60_follows_player_pan_and_keep_in_view() {
        let mut game = Camera {
            pan: Vec2::new(1.0, 0.0),
            ..tactical_camera()
        };
        let ground = |p: [i32; 2]| Some(Vec2::new(p[0] as f32, p[1] as f32));
        game.player_pan_drag([5, 5], [0, 0], ground);
        assert!(!game.is_pan_dragging());
        game.player_pan_drag([5, 5], [1, 1], ground);
        assert!(game.is_pan_dragging());
        // The next frame asks no pan, so `TacticalStep` runs `KeepInView`.
        game.pan_wanted = None;
        let game = keep_in_view_step(game);
        assert!(!game.is_pan_dragging());
    }

    /// `IsPanDragging` 0x0076EF60 only reads (0x0076EF60..0x0076EF96): the grab's anchor and held pan are as they were.
    #[test]
    fn is_pan_dragging_0x0076ef60_changes_nothing() {
        let grab = Some((GRAB_PIXEL, Vec2::new(2.0, 3.0)));
        let game = Camera {
            grab,
            pan: Vec2::new(1.0, 1.0),
            ..tactical_camera()
        };
        assert!(game.is_pan_dragging());
        assert!(game.is_pan_dragging());
        assert_eq!(game.grab, grab);
        assert_eq!(game.pan, Vec2::new(1.0, 1.0));
    }

    /// `KeepInView` 0x00770BB0: with no hostile target in the centre and the creature on the screen (0x00770E72) the pan
    /// is not given the move: the view follows the creature.
    #[test]
    fn keep_in_view_0x00770bb0_follows_a_creature_on_the_screen() {
        let view = tactical_view(Vec3::ZERO);
        assert!(!view.keeps_in_view(Vec2::ZERO, Vec2::new(-1.0, 0.0), &alone()));
        let mut game = Camera {
            target_was: Some(Vec2::new(-1.0, 0.0)),
            focus: Some(Vec3::new(-1.0, 0.0, 0.0)),
            ..tactical_camera()
        };
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.pan, Vec2::ZERO);
    }

    /// `KeepInView` 0x00770BB0 (0x00770E78): the creature off the screen, the pan takes its move, the view holding still,
    /// with or without a hostile target.
    #[test]
    fn keep_in_view_0x00770bb0_a_creature_off_the_screen_holds() {
        let (view, _) = far_creature_and_edge();
        let watched = Watched {
            members: vec![(Vec3::ZERO, false)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        };
        assert!(view.keeps_in_view(Vec2::ZERO, Vec2::new(1.0, 0.0), &watched));
    }

    /// `KeepInView` 0x00770BB0 (0x00770DC5): a hostile target in the centre and every selected member inside the margins
    /// hold the view though the creature is on the screen.
    #[test]
    fn keep_in_view_0x00770bb0_a_hostile_target_and_the_selected_in_view_hold() {
        let view = centre_view([800.0, 400.0]);
        let centre = pixel_point(&view, 400.0, 200.0);
        let watched = Watched {
            members: vec![(centre, true), (pixel_point(&view, 300.0, 250.0), true)],
            spaces: vec![MEMBER_SPACE; 2],
            hostile_targets: vec![centre],
        };
        assert!(view.on_screen(&view.camera(Vec2::ZERO), view.at, NO_MARGIN));
        assert!(view.keeps_in_view(Vec2::ZERO, Vec2::new(1.0, 1.0), &watched));
    }

    /// `KeepInView` 0x00770BB0 (0x00770DAD, 0x00770D73): a selected member off the screen sends it to the creature's own
    /// test (on the screen: followed); an unselected one off the screen is not looked at.
    #[test]
    fn keep_in_view_0x00770bb0_only_selected_members_are_tested() {
        let view = centre_view([800.0, 400.0]);
        let centre = pixel_point(&view, 400.0, 200.0);
        let behind = Vec3::new(0.0, -5.0, 0.0);
        let with = |selected: bool| Watched {
            members: vec![(centre, true), (behind, selected)],
            spaces: vec![MEMBER_SPACE; 2],
            hostile_targets: vec![centre],
        };
        assert!(!view.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &with(true)));
        assert!(view.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &with(false)));
    }

    /// `KeepInView` 0x00770BB0 (0x00770CBE..0x00770D3D): the selected members' height margin is a quarter of the height,
    /// cut to a whole pixel, only for a move along the camera's flat forward, and the width's a quarter of the width only
    /// for one along its right: on 801 by 401 they are 200 and 100.
    #[test]
    fn keep_in_view_0x00770bb0_quarter_margins_only_along_the_move() {
        let view = centre_view([801.0, 401.0]);
        let centre = pixel_point(&view, 400.5, 200.5);
        let (forward, right) = (flat_forward(view.yaw), flat_right(view.yaw));
        let holds = |member: Vec3, moved: Vec2| {
            let watched = Watched {
                members: vec![(member, true)],
                spaces: vec![MEMBER_SPACE],
                hostile_targets: vec![centre],
            };
            view.keeps_in_view(Vec2::ZERO, moved, &watched)
        };
        assert_eq!(
            [(801.0 * SELECTED_MARGIN).trunc(), (401.0 * SELECTED_MARGIN).trunc()],
            [200.0, 100.0]
        );
        let high = pixel_point(&view, 400.5, 99.75);
        assert!(holds(high, Vec2::ZERO), "no move");
        assert!(holds(high, right), "along the right only");
        assert!(!holds(high, forward), "along the forward");
        assert!(
            holds(pixel_point(&view, 400.5, 100.25), forward),
            "y 100 along the forward"
        );
        let left = pixel_point(&view, 199.75, 200.5);
        assert!(holds(left, forward), "along the forward only");
        assert!(!holds(left, right), "along the right");
        assert!(holds(pixel_point(&view, 200.25, 200.5), right), "x 200 along the right");
    }

    /// `KeepInView` 0x00770BB0 (0x00770E4D): a pan longer than the flat way from the creature to the last focus becomes
    /// that way.
    #[test]
    fn keep_in_view_0x00770bb0_a_longer_pan_is_cut_to_the_way() {
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(3.0, 0.0),
            ..tactical_camera()
        });
        assert_eq!(game.pan, Vec2::new(1.0, 0.0));
    }

    /// `KeepInView` 0x00770BB0 (0x00770E08, 0x00770DF0): the pan's height counts in its length, and a cut pan's height is
    /// zeroed: a 1 m pan 0.5 m up is longer than the 1 m way.
    #[test]
    fn keep_in_view_0x00770bb0_the_cut_counts_and_zeroes_the_pan_height() {
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(1.0, 0.0),
            pan_rise: 0.5,
            ..tactical_camera()
        });
        assert_eq!((game.pan, game.pan_rise), (Vec2::new(1.0, 0.0), 0.0));
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(3.0, 0.0),
            pan_rise: 0.5,
            ..tactical_camera()
        });
        assert_eq!((game.pan, game.pan_rise), (Vec2::new(1.0, 0.0), 0.0));
    }

    /// `KeepInView` 0x00770BB0 (0x00770E48): a pan as long as the way, or shorter, is kept with its height.
    #[test]
    fn keep_in_view_0x00770bb0_a_pan_no_longer_than_the_way_is_kept() {
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(1.0, 0.0),
            ..tactical_camera()
        });
        assert_eq!((game.pan, game.pan_rise), (Vec2::new(1.0, 0.0), 0.0));
        let game = keep_in_view_step(Camera {
            pan: Vec2::new(0.5, 0.0),
            pan_rise: 0.5,
            ..tactical_camera()
        });
        assert_eq!((game.pan, game.pan_rise), (Vec2::new(0.5, 0.0), 0.5));
    }

    /// `EaseFocusBackToTarget`: leaving the far end gives a pan up to an ease of the focus; past 60 m it cuts.
    #[test]
    fn leaving_the_tactical_view_eases_a_pan_back() {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched::default();
        let mut game = tactical_camera();
        game.setting = 0.5;
        game.pan = Vec2::new(NEAR_FOCUS, 0.0);
        game.focus = Some(Vec3::new(NEAR_FOCUS, 0.0, 0.0));
        tactical_step(&mut game, &view, &watched, None, FRAME);
        assert_eq!(game.pan, Vec2::ZERO);
        let (from, _, length) = game.easing.unwrap();
        assert_eq!(from, Vec3::new(NEAR_FOCUS, 0.0, 0.0));
        assert!((length - EASE_LEAST).abs() < EPSILON);
        game.easing = None;
        game.pan = Vec2::new(PAST_CUT, 0.0);
        game.focus = Some(Vec3::new(PAST_CUT, 0.0, 0.0));
        tactical_step(&mut game, &view, &watched, None, FRAME);
        assert_eq!(game.pan, Vec2::ZERO);
        assert!(game.easing.is_none());
    }

    /// `EaseFocusBackToTarget` (0x0076F470): the distance is in 3D, the focus to the creature including the height
    /// (0x0076F4B9), and the ease starts whenever it is within 60 m, a focus kept or not (0x0076F4E3).
    #[test]
    fn ease_focus_back_to_target_measures_in_3d_and_always_eases_within_60() {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched::default();
        let mut game = tactical_camera();
        game.setting = SETTING_CLOSER;
        game.pan = Vec2::new(1.0, 0.0);
        // 10 m up: 10 m away though the pan is 1 m.
        game.focus = Some(Vec3::new(0.0, 0.0, FOCUS_UP));
        tactical_step(&mut game, &view, &watched, None, FRAME);
        let (from, _, length) = game.easing.unwrap();
        assert_eq!(from, Vec3::new(0.0, 0.0, FOCUS_UP));
        assert!((length - EASE_FROM_UP).abs() < EPSILON);
        // Past the cut up, with a 1 m pan: cut.
        game.easing = None;
        game.pan = Vec2::new(1.0, 0.0);
        game.focus = Some(Vec3::new(0.0, 0.0, PAST_CUT));
        tactical_step(&mut game, &view, &watched, None, FRAME);
        assert!(game.easing.is_none());
        // No focus kept yet: the ease still starts, from where the pan puts the focus.
        game.pan = Vec2::new(NEAR_FOCUS, 0.0);
        game.focus = None;
        tactical_step(&mut game, &view, &watched, None, FRAME);
        assert_eq!(game.easing.unwrap().0, Vec3::new(NEAR_FOCUS, 0.0, 0.0));
    }

    /// A tactical step with the setting toward the close view, a 1 m pan held with a grab, the focus at `focus` and the
    /// creature at the origin: the camera after it.
    fn eased_back(focus: Vec3) -> Camera {
        let view = tactical_view(Vec3::ZERO);
        let mut game = Camera {
            setting: SETTING_CLOSER,
            pan: Vec2::new(1.0, 0.0),
            grab: Some((GRAB_PIXEL, Vec2::new(1.0, 0.0))),
            focus: Some(focus),
            ..tactical_camera()
        };
        tactical_step(&mut game, &view, &Watched::default(), None, FRAME);
        game
    }

    /// The ease's length for a focus at `focus`.
    fn ease_length(focus: Vec3) -> f32 {
        eased_back(focus).easing.expect("an ease").2
    }

    /// `EaseFocusBackToTarget` (0x0076F49D..0x0076F4C1): the distance is the 3D one, all three lanes: a focus 3 m off in x
    /// and 4 m up is 5 m away.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_measures_the_3d_distance() {
        let want = FOCUS_EASE_SECONDS * (1.0 - 5.0 / BACK_FAR);
        assert!((ease_length(Vec3::new(3.0, 0.0, 4.0)) - want).abs() < EPSILON);
    }

    /// `EaseFocusBackToTarget` (0x0076F4E3): past 60 m no ease starts; at 60 m one does.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_past_60_m_no_ease() {
        assert!(eased_back(Vec3::new(0.0, 0.0, 60.5)).easing.is_none());
        assert!(eased_back(Vec3::new(0.0, BACK_FAR, 0.0)).easing.is_some());
        assert_eq!(BACK_FAR, 60.0);
    }

    /// `VectorEase::Start` (0x0076EE00) from `EaseFocusBackToTarget`: the ease starts at the focus as it stands, with no
    /// time gone.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_eases_from_the_focus() {
        let focus = Vec3::new(2.0, -3.0, 1.0);
        let (from, done, _) = eased_back(focus).easing.unwrap();
        assert_eq!((from, done), (focus, 0.0));
    }

    /// `VectorEase::Start` (0x0076EE34) from `EaseFocusBackToTarget`: the ease's place (+0x160) is the focus it starts
    /// from; with no ease started (past 60 m) it is not written.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_puts_the_eases_place_at_the_focus() {
        let focus = Vec3::new(2.0, -3.0, 1.0);
        assert_eq!(eased_back(focus).eased_at, Some(focus));
        assert_eq!(eased_back(Vec3::new(0.0, 0.0, 61.0)).eased_at, None);
    }

    /// `BeginFocusEase` (0x007707D0) before the ease's first step takes over from the ease's place, the focus the ease
    /// back started at (0x0076EE34), not from the old creature: 3 m from the new creature it eases, though the old
    /// creature is 99 m off.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_a_switch_of_control_takes_over_from_the_focus() {
        let focus = Vec3::new(4.0, 0.0, 0.0);
        let mut game = eased_back(focus);
        game.target_switched(Vec3::new(100.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(game.easing.map(|ease| ease.0), Some(focus));
    }

    /// `EaseFocusBackToTarget` (0x0076F4E5..0x0076F4EB): the length is (1 - d / 60) x 0.6 s, linear in the distance.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_the_length_falls_with_the_distance() {
        for (d, want) in [(0.0, 0.6), (12.0, 0.48), (24.0, 0.36)] {
            let got = ease_length(Vec3::new(d, 0.0, 0.0));
            assert!((got - want).abs() < EPSILON, "d {d}: {got}");
        }
        assert_eq!(FOCUS_EASE_SECONDS, 0.6);
    }

    /// `EaseFocusBackToTarget` (0x0076F4F1..0x0076F504): the length is never under 0.3 s, which it is from 30 m out.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_the_length_is_at_least_the_floor() {
        for d in [30.0, 45.0, 59.0, BACK_FAR] {
            assert_eq!(ease_length(Vec3::new(d, 0.0, 0.0)), FOCUS_EASE_MIN_SECONDS, "d {d}");
        }
        assert_eq!(FOCUS_EASE_MIN_SECONDS, 0.3);
    }

    /// `EaseFocusBackToTarget` calls `ClearPan` (0x0076F521, 0x0076F535) whether it eases or not: the pan and the grab's
    /// offset are zero, the grab's pixel kept.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_clears_the_pan_either_way() {
        for focus in [Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 0.0, PAST_CUT)] {
            let game = eased_back(focus);
            assert_eq!(game.pan, Vec2::ZERO, "focus {focus:?}");
            assert_eq!(game.grab, Some((GRAB_PIXEL, Vec2::ZERO)), "focus {focus:?}");
        }
    }

    /// `TacticalStep` (0x00771060) reaches `EaseFocusBackToTarget` only with the setting off the far end and a pan held,
    /// and while the ease runs it does nothing more: a second step leaves the ease and a new pan alone.
    #[test]
    fn ease_focus_back_to_target_0x0076f470_runs_only_for_a_held_pan_off_the_far_end() {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched::default();
        let mut far = Camera {
            pan: Vec2::new(1.0, 0.0),
            focus: Some(Vec3::new(1.0, 0.0, 0.0)),
            ..tactical_camera()
        };
        tactical_step(&mut far, &view, &watched, None, FRAME);
        assert!(far.easing.is_none());
        let mut still = Camera {
            setting: SETTING_CLOSER,
            focus: Some(Vec3::new(1.0, 0.0, 0.0)),
            ..tactical_camera()
        };
        tactical_step(&mut still, &view, &watched, None, FRAME);
        assert!(still.easing.is_none());
        let mut running = eased_back(Vec3::new(10.0, 0.0, 0.0));
        let ease = running.easing;
        running.pan = Vec2::new(2.0, 0.0);
        tactical_step(&mut running, &view, &watched, None, FRAME);
        assert_eq!(running.easing, ease);
        assert_eq!(running.pan, Vec2::new(2.0, 0.0));
    }

    /// `ClearPan` (0x0076EC00) zeroes the pan and the drag offset only: the pan asked this frame is not its to drop, and a
    /// grab keeps its pixel.
    #[test]
    fn clear_pan_zeroes_the_pan_and_keeps_the_asked_pan_and_the_grab_pixel() {
        let mut game = tactical_camera();
        game.pan = PAN_HELD;
        game.pan_wanted = Some(PAN_ASKED);
        game.grab = Some((GRAB_PIXEL, PAN_HELD));
        game.clear_pan();
        assert_eq!(game.pan, Vec2::ZERO);
        assert_eq!(game.pan_wanted, Some(PAN_ASKED));
        assert_eq!(game.grab, Some((GRAB_PIXEL, Vec2::ZERO)));
    }

    /// `ApplyOrbit` (0x0076EFA0) with the rig's orbit gone: `StartOrbit` (0x006C4790) makes the far pitch (+0x50) the rig's
    /// pitch (+0x20, 0x006C49E5) and starts the record's lag (+0x80, +0x84) and zoom speed (+0x8C) at 0; the rig then
    /// holds the orbit.
    #[test]
    fn apply_orbit_0x0076efa0_starts_the_orbit_anew_when_the_rig_has_none() {
        let mut game = tactical_camera();
        game.pitch = 0.7;
        game.far_pitch = 0.3;
        game.yaw_speed = 1.0;
        game.pitch_speed = 2.0;
        game.zoom_speed = 3.0;
        let mut rig_orbit = false;
        game.apply_orbit(&mut rig_orbit);
        assert!(rig_orbit);
        assert_eq!(game.far_pitch, 0.7);
        assert_eq!(game.pitch, 0.7);
        assert_eq!((game.yaw_speed, game.pitch_speed, game.zoom_speed), (0.0, 0.0, 0.0));
    }

    /// `ApplyOrbit` (0x0076EFA0, the `JNZ` at 0x0076EFC4): with the orbit and look-at held, nothing is started again.
    #[test]
    fn apply_orbit_0x0076efa0_with_the_orbit_held_restarts_nothing() {
        let mut game = tactical_camera();
        game.pitch = 0.7;
        game.far_pitch = 0.3;
        game.yaw_speed = 1.0;
        game.pitch_speed = 2.0;
        game.zoom_speed = 3.0;
        let mut rig_orbit = true;
        game.apply_orbit(&mut rig_orbit);
        assert!(rig_orbit);
        assert_eq!(game.far_pitch, 0.3);
        assert_eq!((game.yaw_speed, game.pitch_speed, game.zoom_speed), (1.0, 2.0, 3.0));
    }

    /// `ApplyOrbit` (0x0076EFA0) runs before the rig's lag (`UpdateOrbit` 0x006C2C20): the first frame after the start turns
    /// as a camera whose lag was at rest, whatever speed the orbit had before the switch.
    #[test]
    fn apply_orbit_0x0076efa0_the_lag_after_the_start_is_from_rest() {
        let mut rest = tactical_camera();
        rest.yaw_speed = 0.0;
        rest.pitch_speed = 0.0;
        let mut spun = rest.clone();
        spun.yaw_speed = 5.0;
        spun.pitch_speed = 5.0;
        let mut rig_orbit = false;
        spun.apply_orbit(&mut rig_orbit);
        rest.orbit_frame(1.0, 0.0, FRAME);
        spun.orbit_frame(1.0, 0.0, FRAME);
        assert_eq!(spun.yaw, rest.yaw);
        assert_eq!(spun.yaw_speed, rest.yaw_speed);
    }

    /// A switch of mode puts the zoom on the setting: `ClearBehaviours` (0x006C4410, from `SwitchMode` 0x00641D30) releases
    /// the orbit's record and zeroes the rig's zoom, and the first explore update's `SetZoom` (0x006C2BF0, from the base
    /// update 0x007EEB70), finding no orbit, writes the rig's zoom itself. A player who zoomed out just before a cutscene
    /// comes back to the camera already at the setting, not easing on from where the zoom stood.
    #[test]
    fn set_zoom_0x006c2bf0_after_a_mode_switch_the_zoom_is_on_the_setting_at_once() {
        let mut game = Camera {
            zoom: 0.9,
            setting: 0.6,
            zoom_speed: 1.5,
            ..Camera::default()
        };
        // `SwitchMode` cleared the rig's records.
        let mut rig_orbit = false;
        game.apply_orbit(&mut rig_orbit);
        game.zoom_frame(NO_INPUT, None, FRAME);
        assert_eq!(game.zoom, 0.6);
        assert_eq!(game.zoom_speed, 0.0);
    }

    /// `SetZoom` (0x006C2BF0) in the first explore update after a switch: the base update (0x007EEB70) runs before
    /// `ApplyOrbit` (0x0076EFA0) starts the orbit, so the setting as that frame's wheel notch left it is written straight
    /// too, and the orbit starts with it as its wanted zoom (`StartOrbit` 0x006C4790, the record's +0x88 from the rig's
    /// +0x24): nothing is left to ease.
    #[test]
    fn set_zoom_0x006c2bf0_a_notch_in_the_first_update_after_a_switch_is_not_eased() {
        let mut game = Camera {
            zoom: 0.9,
            setting: 0.9,
            ..Camera::default()
        };
        let mut rig_orbit = false;
        game.apply_orbit(&mut rig_orbit);
        let notch = ZoomInput {
            notches: -1.0,
            sensitivity: 2.0,
            dialogue: false,
        };
        game.zoom_frame(notch, None, FRAME);
        assert_eq!(game.zoom, game.setting);
        assert!(game.setting < 0.9);
        assert_eq!(game.zoom_speed, 0.0);
    }

    /// `SetZoom` (0x006C2BF0) with the orbit held writes the record's wanted zoom (+0x88) alone: the rig's zoom eases to
    /// it (`UpdateOrbit` 0x006C2C20), in the update after the one that started the orbit as in every later one.
    #[test]
    fn set_zoom_0x006c2bf0_with_the_orbit_held_the_zoom_eases() {
        let mut game = Camera {
            zoom: 0.9,
            setting: 0.9,
            ..Camera::default()
        };
        let mut rig_orbit = false;
        game.apply_orbit(&mut rig_orbit);
        game.zoom_frame(NO_INPUT, None, FRAME);
        game.setting = 0.6;
        game.apply_orbit(&mut rig_orbit);
        game.zoom_frame(NO_INPUT, None, FRAME);
        assert!(game.zoom < 0.9 && game.zoom > 0.6, "{}", game.zoom);
    }

    /// `IsTacticalView` (0x0076EF10): the view flag (+0x90) set is tactical, clear is not.
    #[test]
    fn is_tactical_view_answers_the_view_flag() {
        let mut game = tactical_camera();
        game.tactical_view = true;
        assert!(game.is_tactical_view());
        game.tactical_view = false;
        assert!(!game.is_tactical_view());
    }

    /// `IsTacticalView` (0x0076EF10) only reads the flag: asking again answers the same and leaves it.
    #[test]
    fn is_tactical_view_leaves_the_flag() {
        for flag in [true, false] {
            let mut game = tactical_camera();
            game.tactical_view = flag;
            assert_eq!(game.is_tactical_view(), flag);
            assert_eq!(game.is_tactical_view(), flag);
            assert_eq!(game.tactical_view, flag);
        }
    }

    /// `ClearPan` (0x0076EC00) only stores zeroes: with no grab running it zeroes the pan and starts none.
    #[test]
    fn clear_pan_without_a_grab_zeroes_the_pan_and_starts_no_grab() {
        let mut game = tactical_camera();
        game.pan = PAN_HELD;
        game.grab = None;
        game.clear_pan();
        assert_eq!(game.pan, Vec2::ZERO);
        assert_eq!(game.grab, None);
    }

    /// `GetFocusOffset` (0x0076EBB0): the grab's offset (+0xF0) and the pan (+0x100) summed are the one offset of the focus
    /// from the creature. `TacticalStep` with no focus kept puts the focus at the creature plus it, which the ease back
    /// starts from; `ClearPan` then zeroes both parts, so the offset is none and the focus goes back on the creature.
    #[test]
    fn get_focus_offset_0x0076ebb0_puts_the_focus_at_the_creature_plus_the_offset() {
        let at = Vec3::new(1.0, 2.0, 0.5);
        let view = tactical_view(at);
        let mut game = tactical_camera();
        game.setting = 0.5;
        game.focus = None;
        game.pan = Vec2::new(3.0, 4.0);
        game.grab = Some((GRAB_PIXEL, Vec2::new(3.0, 4.0)));
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.easing.unwrap().0, Vec3::new(4.0, 6.0, 0.5));
        assert_eq!(game.pan, Vec2::ZERO);
        assert_eq!(game.grab, Some((GRAB_PIXEL, Vec2::ZERO)));
    }

    /// `GetFocusOffset` (0x0076EBB0) stores only to the caller's out (0x0076EBCA): a step that reads the offset with a
    /// member on the screen, nothing asked and the creature standing still leaves it as it was, frame after frame.
    #[test]
    fn get_focus_offset_0x0076ebb0_reading_the_offset_leaves_it() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = tactical_camera();
        let held = Vec2::new(0.0, 1.0);
        game.pan = held;
        game.focus = Some(held.extend(0.0));
        game.target_was = Some(Vec2::ZERO);
        for _ in 0..3 {
            tactical_step(&mut game, &view, &alone(), None, FRAME);
            assert_eq!(game.pan, held);
        }
    }

    /// `PullToParty` (0x0076FDD0): the nearest member is by x and y alone (0x0076FEAB), one 256 m or more off is never
    /// chosen over member 0 (0x0076FE46), and with no member the speed is left as it was (0x0076FE32).
    #[test]
    fn pull_to_party_picks_by_xy_from_member_zero_and_leaves_the_speed_without_members() {
        let view = tactical_view(Vec3::ZERO);
        let pulled = |members: Vec<(Vec3, bool)>, speed: f32| {
            let watched = Watched {
                spaces: vec![MEMBER_SPACE; members.len()],
                members,
                hostile_targets: vec![],
            };
            let mut game = tactical_camera();
            game.pan = OFF_SCREEN;
            game.focus = Some(OFF_SCREEN.extend(0.0));
            game.pull_party = speed;
            tactical_step(&mut game, &view, &watched, None, FRAME);
            game
        };
        // The members stand near the creature, 60 m from the focus, so none is on the screen and the pull grows. By x and y
        // alone `MEMBER_BELOW` is nearer the focus (the pan goes along x); in 3D `MEMBER_UP` would be.
        let a = pulled(vec![MEMBER_UP, MEMBER_BELOW], 1.0);
        assert!(a.pan.x > 0.0, "{:?}", a.pan);
        // Every member 256 m or more off in x and y: member 0 (along x), not the nearer second (along -y only).
        let b = pulled(vec![MEMBER_FAR_X, MEMBER_FAR_Y], 1.0);
        assert!(b.pan.x > 0.0, "{:?}", b.pan);
        // No member: the speed stays.
        assert_eq!(pulled(vec![], SPEED_HELD).pull_party, SPEED_HELD);
    }

    /// A tactical step with the pan at `pan` and height `rise`, the last focus at `focus`, the pull's speed at `speed` and
    /// the party `members`: the camera after it.
    fn pull_step(pan: Vec2, rise: f32, focus: Vec3, speed: f32, members: Vec<(Vec3, bool)>) -> Camera {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched {
            spaces: vec![MEMBER_SPACE; members.len()],
            members,
            hostile_targets: vec![],
        };
        let mut game = tactical_camera();
        game.pan = pan;
        game.pan_rise = rise;
        game.focus = Some(focus);
        game.pull_party = speed;
        tactical_step(&mut game, &view, &watched, None, FRAME);
        game
    }

    /// `PullToParty` (0x0076FE0D..0x0076FE1C): a pan under `PAN_MIN_SQ` in 3D zeroes the speed and moves nothing.
    #[test]
    fn pull_to_party_0x0076fdd0_a_pan_under_the_least_zeroes_the_speed() {
        let tiny = Vec2::new(1e-4, 0.0);
        assert!(tiny.length_squared() < PAN_MIN_SQ);
        let game = pull_step(tiny, 0.0, OFF_SCREEN.extend(0.0), SPEED_HELD, vec![(Vec3::ZERO, true)]);
        assert_eq!(game.pull_party, 0.0);
        assert_eq!(game.pan, tiny);
        assert_eq!(game.pan_rise, 0.0);
        let still = pull_step(
            Vec2::ZERO,
            0.0,
            OFF_SCREEN.extend(0.0),
            SPEED_HELD,
            vec![(Vec3::ZERO, true)],
        );
        assert_eq!(still.pull_party, 0.0);
        assert_eq!(still.pan, Vec2::ZERO);
    }

    /// `PullToParty` (0x0076FE01): the pan's height counts in its length, so a pan with no x and y but a height pulls.
    #[test]
    fn pull_to_party_0x0076fdd0_a_pan_height_alone_still_pulls() {
        let game = pull_step(
            Vec2::ZERO,
            1.0,
            OFF_SCREEN.extend(1.0),
            SPEED_HELD,
            vec![(Vec3::ZERO, true)],
        );
        assert_eq!(game.pull_party, SPEED_HELD + PARTY_PULL * FRAME);
        assert!(game.pan.y < 0.0, "{:?}", game.pan);
    }

    /// `PullToParty` (0x0076FE32, 0x0076FE40): with no member neither the speed nor the pan moves.
    #[test]
    fn pull_to_party_0x0076fdd0_no_member_moves_nothing() {
        let game = pull_step(OFF_SCREEN, 1.0, OFF_SCREEN.extend(1.0), SPEED_HELD, vec![]);
        assert_eq!(game.pull_party, SPEED_HELD);
        assert_eq!(game.pan, OFF_SCREEN);
        assert_eq!(game.pan_rise, 1.0);
    }

    /// `PullToParty` (0x0076FECA): a later member as near as the best is not taken, so of two members tied in x and y the
    /// first is pulled toward.
    #[test]
    fn pull_to_party_0x0076fdd0_a_tie_keeps_the_earlier_member() {
        let east = (Vec3::new(100.0, OFF_SCREEN.y, 0.0), true);
        let west = (Vec3::new(-100.0, OFF_SCREEN.y, 0.0), true);
        let focus = OFF_SCREEN.extend(0.0);
        assert!(pull_step(OFF_SCREEN, 0.0, focus, SPEED_HELD, vec![east, west]).pan.x > 0.0);
        assert!(pull_step(OFF_SCREEN, 0.0, focus, SPEED_HELD, vec![west, east]).pan.x < 0.0);
    }

    /// `PullToParty` (0x0076FF40..0x0076FF63, 0x0076FF91): with a member on the screen the speed falls by 30² dt and stops
    /// at 0, never below; at 0 the pan (and its height) does not move.
    #[test]
    fn pull_to_party_0x0076fdd0_the_falling_speed_stops_at_zero_and_moves_nothing() {
        let pan = Vec2::new(0.0, 1.0);
        // The last focus is 2 m from the creature, farther than the pan with its height is long, so the step's
        // `KeepInView` (0x00770BB0) after the pull does not cut the pan and zero its height (0x00770E4D..0x00770E52).
        let focus = Vec3::new(0.0, 2.0, 0.0);
        // The speed held (7) is under one frame's fall (30² / 30 = 30), so the fall would take it below 0.
        let game = pull_step(pan, 0.5, focus, SPEED_HELD, vec![(Vec3::ZERO, true)]);
        assert_eq!(game.pull_party, 0.0);
        assert_eq!(game.pan, pan);
        assert_eq!(game.pan_rise, 0.5);
        // A speed the fall does not use up is left with the rest.
        let fast = 40.0;
        let rest = pull_step(pan, 0.5, focus, fast, vec![(Vec3::ZERO, true)]);
        assert_eq!(rest.pull_party, fast - PARTY_PULL * PARTY_PULL * FRAME);
        assert!(rest.pull_party > 0.0);
    }

    /// `PullToParty` (0x0076FF97..0x00770018): the pan and its height move by (way x speed) x dt, the way the 3D direction
    /// from the last focus to the member normalised, the speed this frame's.
    #[test]
    fn pull_to_party_0x0076fdd0_moves_the_pan_and_its_height_along_the_3d_way() {
        let member = Vec3::new(0.0, 0.0, -80.0);
        let focus = OFF_SCREEN.extend(0.0);
        let game = pull_step(OFF_SCREEN, 0.0, focus, SPEED_HELD, vec![(member, true)]);
        let speed = SPEED_HELD + PARTY_PULL * FRAME;
        assert_eq!(game.pull_party, speed);
        let way = (member - focus).normalized();
        assert_eq!(
            game.pan,
            Vec2::new(
                OFF_SCREEN.x + way.x * speed * FRAME,
                OFF_SCREEN.y + way.y * speed * FRAME
            )
        );
        assert_eq!(game.pan_rise, way.z * speed * FRAME);
        assert!(game.pan_rise < 0.0);
    }

    /// A tactical step during a grab that holds the pan `held` (+0x100), the focus offset (the held pan and the drag) at
    /// `OFF_SCREEN`, where the last focus is; the party is one member at the origin, out of sight.
    fn pull_step_in_a_grab(held: Vec2) -> Camera {
        let view = tactical_view(Vec3::ZERO);
        let watched = Watched {
            spaces: vec![MEMBER_SPACE],
            members: vec![(Vec3::ZERO, true)],
            hostile_targets: vec![],
        };
        let mut game = Camera {
            pan: OFF_SCREEN,
            grab: Some((GRAB_PIXEL, held)),
            focus: Some(OFF_SCREEN.extend(0.0)),
            pull_party: SPEED_HELD,
            ..tactical_camera()
        };
        tactical_step(&mut game, &view, &watched, None, FRAME);
        game
    }

    /// `PullToParty` (0x0076FDD9..0x0076FE1C): the pan tested is +0x100 alone, not the drag (+0xF0) with it. In a grab
    /// that holds no pan the speed is zeroed and nothing moves, though the focus offset is 60 m; one that holds a pan
    /// pulls.
    #[test]
    fn pull_to_party_0x0076fdd0_tests_the_pan_without_a_grabs_drag() {
        let none = pull_step_in_a_grab(Vec2::ZERO);
        assert_eq!(none.pull_party, 0.0);
        assert_eq!(none.pan, OFF_SCREEN);
        assert_eq!(none.grab, Some((GRAB_PIXEL, Vec2::ZERO)));
        let some = pull_step_in_a_grab(PAN_HELD);
        assert_eq!(some.pull_party, SPEED_HELD + PARTY_PULL * FRAME);
    }

    /// `PullToParty` (0x0076FFBF, 0x00770018): the move is added to +0x100, the drag (+0xF0) untouched, so the pan a grab
    /// holds moves by what the focus offset moves by.
    #[test]
    fn pull_to_party_0x0076fdd0_moves_the_pan_a_grab_holds_and_leaves_its_drag() {
        let game = pull_step_in_a_grab(PAN_HELD);
        let speed = SPEED_HELD + PARTY_PULL * FRAME;
        let way = (Vec3::ZERO - OFF_SCREEN.extend(0.0)).normalized();
        let by = Vec2::new(way.x * speed * FRAME, way.y * speed * FRAME);
        assert!(by.y < 0.0);
        assert_eq!(game.pan, OFF_SCREEN + by);
        assert_eq!(game.grab, Some((GRAB_PIXEL, PAN_HELD + by)));
    }

    /// `ClearPan` (0x0076EC00) zeroes the pan's height (+0x108) with x and y, so the next pull finds no pan and zeroes the
    /// speed.
    #[test]
    fn clear_pan_zeroes_the_pan_height_and_the_next_pull_stops() {
        let mut game = Camera {
            pan: PAN_HELD,
            pan_rise: 1.0,
            ..tactical_camera()
        };
        game.clear_pan();
        assert_eq!(game.pan_rise, 0.0);
        let after = pull_step(
            game.pan,
            game.pan_rise,
            OFF_SCREEN.extend(0.0),
            SPEED_HELD,
            vec![(Vec3::ZERO, true)],
        );
        assert_eq!(after.pull_party, 0.0);
    }

    /// The creature alone at the origin, the tactical camera's party.
    fn alone() -> Watched {
        Watched {
            members: vec![(Vec3::ZERO, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![],
        }
    }

    /// `TacticalStep` (0x00771060) returns at once while the focus's ease runs (+0x188, 0x0077107E): the pan, the pull's speed
    /// and the grab stay, and the frame's asked pan is gone.
    #[test]
    fn tactical_step_leaves_everything_while_the_focus_eases() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = tactical_camera();
        let easing = Some((Vec3::new(1.0, 2.0, 0.0), 0.1, 0.5));
        game.easing = easing;
        game.pan = PAN_HELD;
        game.pull_party = SPEED_HELD;
        game.grab = Some((GRAB_PIXEL, PAN_HELD));
        game.pan_wanted = Some(PAN_ASKED);
        game.focus = Some(Vec3::ZERO);
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.pan, PAN_HELD);
        assert_eq!(game.pull_party, SPEED_HELD);
        assert_eq!(game.grab, Some((GRAB_PIXEL, PAN_HELD)));
        assert_eq!(game.pan_wanted, None);
        assert_eq!(game.easing, easing);
    }

    /// `TacticalStep` calls `EaseTacticalHeight` (0x00770030) before its test of the focus's ease (0x00771079): the party's
    /// height eases on while the focus eases.
    #[test]
    fn the_party_height_eases_while_the_focus_eases() {
        let mut game = tactical_camera();
        game.easing = Some((Vec3::ZERO, 0.0, 0.5));
        game.party_z = Some(0.0);
        let members = [(Vec3::new(0.0, 0.0, 10.0), true)];
        game.step_party_height(&members, FRAME);
        let goal = party_height(&members).unwrap();
        let expected = (goal / PARTY_EASE * FRAME).min(goal);
        assert_eq!(game.party_z, Some(expected));
        assert!(expected > 0.0);
    }

    /// `TacticalStep` with the setting off the far end and no pan (its squared length not above 0, 0x007710D1): no ease
    /// starts and nothing changes.
    #[test]
    fn tactical_step_off_the_far_end_without_a_pan_does_nothing() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = tactical_camera();
        game.setting = 0.5;
        game.focus = Some(Vec3::ZERO);
        game.pull_party = SPEED_HELD;
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert!(game.easing.is_none());
        assert_eq!(game.pan, Vec2::ZERO);
        assert_eq!(game.pull_party, SPEED_HELD);
    }

    /// `TacticalStep` hands `PullToParty` whether a member is on the screen (0x0077110C): with a pan, on the screen the
    /// speed falls 900 m/s² to nothing, off it grows 30 m/s².
    #[test]
    fn tactical_step_hands_the_party_in_view_to_the_pull() {
        let view = tactical_view(Vec3::ZERO);
        let step = |pan: Vec2| {
            let mut game = tactical_camera();
            game.pan = pan;
            game.focus = Some(pan.extend(0.0));
            game.pull_party = SPEED_HELD;
            tactical_step(&mut game, &view, &alone(), None, FRAME);
            game.pull_party
        };
        assert_eq!(
            step(Vec2::new(0.0, 1.0)),
            (SPEED_HELD - PARTY_PULL * PARTY_PULL * FRAME).max(0.0)
        );
        assert_eq!(step(OFF_SCREEN), SPEED_HELD + PARTY_PULL * FRAME);
    }

    /// `TacticalStep` with no member on the screen (0x00771113) runs neither `PlayerPan` nor `KeepInView`: the asked pan
    /// is dropped, and the pan moves by the pull alone.
    #[test]
    fn tactical_step_drops_the_asked_pan_with_no_member_on_the_screen() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = tactical_camera();
        game.pan = OFF_SCREEN;
        game.focus = Some(OFF_SCREEN.extend(0.0));
        game.pan_wanted = Some(Vec2::ZERO);
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        let pull = PARTY_PULL * FRAME;
        assert_eq!(game.pan, Vec2::new(0.0, OFF_SCREEN.y - pull * FRAME));
        assert_eq!(game.pan_wanted, None);
    }

    /// `TacticalStep` with a member on the screen and the player panning (0x007711F5) goes to `PlayerPan`: the asked pan is
    /// kept where the moved camera still shows a member.
    #[test]
    fn tactical_step_gives_an_asked_pan_to_player_pan() {
        let view = tactical_view(Vec3::ZERO);
        let mut game = tactical_camera();
        game.focus = Some(Vec3::ZERO);
        game.pan_wanted = Some(Vec2::new(0.0, 3.0));
        tactical_step(&mut game, &view, &alone(), None, FRAME);
        assert_eq!(game.pan, Vec2::new(0.0, 3.0));
    }

    /// `ReadInput` (0x007EDD17-0x007EDD46): left gives x -1 and wins over right, up gives y 1 and wins over down.
    #[test]
    fn read_input_pan_takes_left_and_up_first() {
        assert_eq!(read_input_pan(true, false, false, false), [-1.0, 0.0]);
        assert_eq!(read_input_pan(false, true, false, false), [1.0, 0.0]);
        assert_eq!(read_input_pan(false, false, true, false), [0.0, 1.0]);
        assert_eq!(read_input_pan(false, false, false, true), [0.0, -1.0]);
        assert_eq!(read_input_pan(true, true, true, true), [-1.0, 1.0]);
        assert_eq!(read_input_pan(false, false, false, false), [0.0; 2]);
    }

    /// `ReadInput`: any arrow down is a pan (the flag at 0x007EDD15), which keeps the screen's edge out (0x007EE520), even
    /// with the cursor on the edge; with no arrow the edge pans.
    #[test]
    fn an_arrow_down_keeps_the_screens_edge_out() {
        let size = [800.0, 400.0];
        let corner = Some(([0.0, 0.0], size));
        for arrows in [
            [true, false, false, false],
            [false, true, false, false],
            [false, false, true, false],
            [false, false, false, true],
            [true, true, false, false],
            [false, false, true, true],
        ] {
            let pan = read_input_pan(arrows[0], arrows[1], arrows[2], arrows[3]);
            assert_ne!(pan, [0.0; 2], "{arrows:?}");
            assert_eq!(read_input_edge_pan(pan, true, false, corner), pan, "{arrows:?}");
        }
        assert_eq!(read_input_edge_pan([0.0; 2], true, false, corner), [-1.0, 1.0]);
    }

    /// `ReadInput`'s edge (0x007EE55E, 0x007EE571): not with the edge panning off, nor with the middle button held.
    #[test]
    fn the_screens_edge_pans_only_on_with_the_middle_button_up() {
        let size = [800.0, 400.0];
        let left = Some(([0.0, 200.0], size));
        assert_eq!(read_input_edge_pan([0.0; 2], true, false, left), [-1.0, 0.0]);
        assert_eq!(read_input_edge_pan([0.0; 2], false, false, left), [0.0; 2]);
        assert_eq!(read_input_edge_pan([0.0; 2], true, true, left), [0.0; 2]);
    }

    /// `ReadInput`'s edge (0x007EE662): with no cursor the pan is nothing.
    #[test]
    fn the_screens_edge_pans_nothing_with_no_cursor() {
        assert_eq!(read_input_edge_pan([0.0; 2], true, false, None), [0.0; 2]);
    }

    /// `ReadInput` (0x007EE15E): with the drag's vertical mickeys nonzero the zoom is 0, the keys and the wheel both lost.
    #[test]
    fn read_input_zoom_is_nothing_while_the_drag_moves_the_mouse_up_or_down() {
        assert_eq!(read_input_zoom(2.0, false, false, 1.0, 2.0, FRAME), 0.0);
        assert_eq!(read_input_zoom(0.0, true, false, -3.0, 2.0, FRAME), 0.0);
        assert_eq!(read_input_zoom(0.0, false, true, 1.0, 2.0, FRAME), 0.0);
    }

    /// `ReadInput` (0x007EE1E7, 0x007EE220): zoom-in held gives MouseZoomSensitivity x dt x 5 and wins over zoom-out, which
    /// gives as much the other way; a held key leaves the wheel out.
    #[test]
    fn read_input_zoom_takes_the_zoom_in_key_first_and_drops_the_wheel() {
        let (sensitivity, dt) = (2.0, FRAME);
        let key = sensitivity * dt * ZOOM_KEY_RATE;
        assert_eq!(read_input_zoom(0.0, true, false, 0.0, sensitivity, dt), key);
        assert_eq!(read_input_zoom(0.0, false, true, 0.0, sensitivity, dt), -key);
        assert_eq!(read_input_zoom(0.0, true, true, 0.0, sensitivity, dt), key);
        assert_eq!(read_input_zoom(3.0, true, false, 0.0, sensitivity, dt), key);
        assert_eq!(read_input_zoom(3.0, false, true, 0.0, sensitivity, dt), -key);
    }

    /// `ReadInput` (0x007EE245): with no key and no vertical mickeys the zoom is the wheel's notches gathered.
    #[test]
    fn read_input_zoom_is_the_wheel_with_no_key() {
        assert_eq!(read_input_zoom(3.0, false, false, 0.0, 2.0, FRAME), 3.0);
        assert_eq!(read_input_zoom(-1.0, false, false, 0.0, 2.0, FRAME), -1.0);
    }

    /// `ReadInput` (0x007EE279): a frame the mouse turns leaves the A/D ramp as it is, latched or not.
    #[test]
    fn a_mouse_turn_leaves_the_key_ramp() {
        for latched in [false, true] {
            let mut game = tactical_camera();
            game.turn_ramp = 0.5;
            assert_eq!(game.key_turn(1.0, latched, false, 2.0, FRAME), None);
            assert_eq!(game.turn_ramp, 0.5, "latched {latched}");
        }
    }

    /// `ReadInput` (0x007EE287, 0x007EE3F7): with no mouse turn, a latched drag or neither key sets the ramp to 0 and turns
    /// nothing.
    #[test]
    fn a_latched_drag_or_no_key_sets_the_ramp_to_nothing() {
        let mut game = tactical_camera();
        game.turn_ramp = 0.5;
        assert_eq!(game.key_turn(1.0, true, false, 0.0, FRAME), None);
        assert_eq!(game.turn_ramp, 0.0);
        game.turn_ramp = -0.5;
        assert_eq!(game.key_turn(0.0, false, false, 0.0, FRAME), None);
        assert_eq!(game.turn_ramp, 0.0);
    }

    /// `ReadInput` (0x007EE2AE-0x007EE3F5): A takes the ramp to clamp(r - 3 dt, -1, -0.1), D to clamp(r + 3 dt, 0.1, 1), and
    /// the ramp is the turn's rate.
    #[test]
    fn the_key_ramp_grows_three_a_second_between_a_tenth_and_one() {
        let mut game = tactical_camera();
        // From nothing: at once a tenth.
        assert_eq!(game.key_turn(-1.0, false, false, 0.0, 0.01), Some(-0.1));
        assert_eq!(game.key_turn(1.0, false, false, 0.0, 0.01), Some(0.1));
        game.turn_ramp = 0.5;
        assert_eq!(game.key_turn(1.0, false, false, 0.0, 0.1), Some(0.5 + 3.0 * 0.1));
        game.turn_ramp = 0.9;
        assert_eq!(game.key_turn(1.0, false, false, 0.0, 0.1), Some(1.0));
        game.turn_ramp = -0.9;
        assert_eq!(game.key_turn(-1.0, false, false, 0.0, 0.1), Some(-1.0));
        // D after A: up from -0.5 by 0.3 is still under a tenth, so a tenth.
        game.turn_ramp = -0.5;
        assert_eq!(game.key_turn(1.0, false, false, 0.0, 0.1), Some(0.1));
        assert_eq!(game.turn_ramp, 0.1);
    }

    /// `ReadInput` (0x007EE0D6-0x007EE18F): whole mickeys x MouseSensitivity x 0.04 x 0.05 / dt, clamped to 20 either way.
    #[test]
    fn read_input_rate_scales_whole_mickeys_and_clamps_at_twenty() {
        let (sensitivity, dt) = (2.0, 0.1);
        assert_eq!(read_input_rate(10.0, sensitivity, dt), 10.0 * MICKEY * sensitivity / dt);
        // Whole mickeys: 10.4 counts as 10.
        assert_eq!(
            read_input_rate(10.4, sensitivity, dt),
            read_input_rate(10.0, sensitivity, dt)
        );
        assert_eq!(read_input_rate(1.0e6, sensitivity, dt), ORBIT_RATE_MAX);
        assert_eq!(read_input_rate(-1.0e6, sensitivity, dt), -ORBIT_RATE_MAX);
        assert_eq!(read_input_rate(0.0, sensitivity, dt), 0.0);
    }

    /// `ReadInput` (0x007EDF6D-0x007EDFEA): the vertical mickeys are read only latched with the act button held, and not in the
    /// tactical view (0x007EDF91), where the zoom is then not dropped.
    #[test]
    fn read_input_reads_no_vertical_mickeys_in_the_tactical_view() {
        let mut game = tactical_camera();
        game.tactical_view = false;
        assert_eq!(game.read_input_pitch_mickeys(true, 4.4), 4.0);
        assert_eq!(game.read_input_pitch_mickeys(false, 4.0), 0.0);
        game.tactical_view = true;
        let mickeys = game.read_input_pitch_mickeys(true, 4.0);
        assert_eq!(mickeys, 0.0);
        assert_eq!(read_input_zoom(3.0, false, false, mickeys, 2.0, FRAME), 3.0);
    }

    /// `ReadInput` (0x007EE460-0x007EE47F): latched, or in the tactical view, the rig's trail is cleared; else it stays.
    #[test]
    fn read_input_clears_the_trail_latched_or_tactical() {
        let armed = || {
            let mut trail = Trail::default();
            trail.arm();
            trail
        };
        let mut game = tactical_camera();
        game.tactical_view = false;
        game.trail = armed();
        game.read_input_trail(false);
        assert_eq!(game.trail, armed());
        game.read_input_trail(true);
        assert_eq!(game.trail, Trail::default());
        game.tactical_view = true;
        game.trail = armed();
        game.read_input_trail(false);
        assert_eq!(game.trail, Trail::default());
    }

    /// `ReadInput` (0x007EE497, 0x007EE4B9): InvertXAxis negates the turn's rate, InvertYAxis the tilt's, each alone.
    #[test]
    fn read_input_inverts_the_turn_and_the_tilt() {
        assert_eq!(read_input_tilt([1.0, 2.0], [false, false], false, false), [1.0, 2.0]);
        assert_eq!(read_input_tilt([1.0, 2.0], [true, false], false, false), [-1.0, 2.0]);
        assert_eq!(read_input_tilt([1.0, 2.0], [false, true], false, false), [1.0, -2.0]);
        assert_eq!(read_input_tilt([1.0, 2.0], [true, true], false, false), [-1.0, -2.0]);
    }

    /// `ReadInput` (0x007EE4C3-0x007EE50F): Home adds 0.4 to the tilt, else End takes it away, Home winning with both; after
    /// the invert, which the keys' part is not turned by.
    #[test]
    fn read_input_adds_the_tilt_keys_after_the_invert() {
        assert_eq!(
            read_input_tilt([0.0, 2.0], [false, false], true, false),
            [0.0, 2.0 + TILT_KEY_RATE]
        );
        assert_eq!(
            read_input_tilt([0.0, 2.0], [false, false], false, true),
            [0.0, 2.0 - TILT_KEY_RATE]
        );
        assert_eq!(
            read_input_tilt([0.0, 0.0], [false, false], true, true),
            [0.0, TILT_KEY_RATE]
        );
        assert_eq!(
            read_input_tilt([0.0, 2.0], [false, true], true, false),
            [0.0, -2.0 + TILT_KEY_RATE]
        );
        assert_eq!(
            read_input_tilt([0.0, 0.0], [false, true], false, true),
            [0.0, -TILT_KEY_RATE]
        );
    }

    /// ReadInput's edge (0x007EE515): within a pixel of the left or the top edge, -1 x and +1 y; of the right or the bottom,
    /// +1 x and -1 y; elsewhere nothing.
    #[test]
    fn the_screens_edge_pans_within_a_pixel() {
        let size = [1920.0, 1080.0];
        assert_eq!(edge_pan([0.0, 500.0], size), [-1.0, 0.0]);
        assert_eq!(edge_pan([1919.0, 500.0], size), [1.0, 0.0]);
        assert_eq!(edge_pan([900.0, 0.0], size), [0.0, 1.0]);
        assert_eq!(edge_pan([900.0, 1079.0], size), [0.0, -1.0]);
        assert_eq!(edge_pan([1.0, 1.0], size), [0.0; 2]);
        assert_eq!(edge_pan([1918.0, 1078.0], size), [0.0; 2]);
        assert_eq!(edge_pan([0.0, 0.0], size), [-1.0, 1.0]);
    }

    /// GetCursorEdge (0x004139C0): no client point (GetCursorPos or ScreenToClient failed) is false, no edge.
    #[test]
    fn no_cursor_point_reads_no_edge() {
        assert_eq!(get_cursor_edge(None, [1920, 1080]), None);
    }

    /// GetCursorEdge: x under 1 (0 or off the left) is -1.
    #[test]
    fn cursor_x_under_one_is_the_left_edge() {
        assert_eq!(get_cursor_edge(Some([0, 500]), [1920, 1080]), Some([-1, 0]));
        assert_eq!(get_cursor_edge(Some([-40, 500]), [1920, 1080]), Some([-1, 0]));
        assert_eq!(get_cursor_edge(Some([1, 500]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: x from the back buffer's width less 1 (slot 0x40), on or past it, is 1; under it 0.
    #[test]
    fn cursor_x_from_width_less_one_is_the_right_edge() {
        assert_eq!(get_cursor_edge(Some([1919, 500]), [1920, 1080]), Some([1, 0]));
        assert_eq!(get_cursor_edge(Some([2500, 500]), [1920, 1080]), Some([1, 0]));
        assert_eq!(get_cursor_edge(Some([1918, 500]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: y under 1 is -1 (the top: y counts down).
    #[test]
    fn cursor_y_under_one_is_the_top_edge() {
        assert_eq!(get_cursor_edge(Some([900, 0]), [1920, 1080]), Some([0, -1]));
        assert_eq!(get_cursor_edge(Some([900, -3]), [1920, 1080]), Some([0, -1]));
        assert_eq!(get_cursor_edge(Some([900, 1]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: y from the back buffer's height less 1 (slot 0x3C) is 1 (the bottom); under it 0.
    #[test]
    fn cursor_y_from_height_less_one_is_the_bottom_edge() {
        assert_eq!(get_cursor_edge(Some([900, 1079]), [1920, 1080]), Some([0, 1]));
        assert_eq!(get_cursor_edge(Some([900, 1300]), [1920, 1080]), Some([0, 1]));
        assert_eq!(get_cursor_edge(Some([900, 1078]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: each axis on its own, x against the width and y against the height (a corner is both; a point
    /// past the height but inside the width is not a right edge).
    #[test]
    fn cursor_axes_are_judged_apart() {
        assert_eq!(get_cursor_edge(Some([0, 0]), [800, 600]), Some([-1, -1]));
        assert_eq!(get_cursor_edge(Some([799, 599]), [800, 600]), Some([1, 1]));
        assert_eq!(get_cursor_edge(Some([0, 599]), [800, 600]), Some([-1, 1]));
        assert_eq!(get_cursor_edge(Some([700, 300]), [800, 600]), Some([0, 0]));
        assert_eq!(get_cursor_edge(Some([300, 700]), [800, 600]), Some([0, 1]));
    }

    /// The pull-in (#151) with a wall: the camera is pulled toward the pivot at 15 m/s while the ray is clear, never
    /// past the wanted distance, and let out again by the release when the wall is gone.
    struct Wall(Option<Vec3>);
    impl Sweeps for Wall {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            self.0
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    #[test]
    fn the_pull_in_follows_a_wall_in_and_lets_go_when_it_is_gone() {
        let mut cam = Camera {
            zoom: 1.0,
            ..Camera::default()
        };
        let (pivot, raw) = (Vec3::new(0.0, 0.0, 1.8), Vec3::new(0.0, 3.0, 1.8));
        let wall = Wall(Some(Vec3::new(0.0, 2.0, 1.8)));
        let mut eye = raw;
        for _ in 0..60 {
            eye = cam.pull_in(Some(&wall), raw, pivot, 1.0 / 30.0);
        }
        // Touching at 2 m from the pivot: the pull is 1 m less the capsule's 0.25 radius wanted of min(|touch - raw|, ...).
        assert!((cam.pull - 1.0).abs() < 1e-4, "{}", cam.pull);
        assert!((eye.y - 2.0).abs() < 1e-4);
        let open = Wall(None);
        for _ in 0..120 {
            eye = cam.pull_in(Some(&open), raw, pivot, 1.0 / 30.0);
        }
        assert_eq!(cam.pull, 0.0);
        assert_eq!(eye, raw);
    }

    /// A pull-in scene for `ApplyPullInHit` (0x006C32C0): the sweep's touch, and whether the ray back to the centre is clear.
    struct Hit {
        touch: Option<Vec3>,
        clear: bool,
    }
    impl Sweeps for Hit {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            self.touch
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            self.clear
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    /// A scene for the release (`ReleasePullIn` 0x006C35A0): the pull-in's own sweep from the pivot finds nothing, and any
    /// other sweep touches where `solid`; every sweep is recorded.
    struct Release {
        solid: bool,
        swept: std::cell::RefCell<Vec<(Vec3, Vec3, f32, u32)>>,
    }
    impl Release {
        fn new(solid: bool) -> Self {
            Self {
                solid,
                swept: std::cell::RefCell::new(Vec::new()),
            }
        }
        /// The sweeps that did not start at the pivot (the release's).
        fn releases(&self) -> Vec<(Vec3, Vec3, f32, u32)> {
            self.swept
                .borrow()
                .iter()
                .copied()
                .filter(|s| s.0 != RELEASE_PIVOT)
                .collect()
        }
    }
    impl Sweeps for Release {
        fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
            self.swept.borrow_mut().push((from, to, radius, mask));
            (self.solid && from != RELEASE_PIVOT).then_some(to)
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    const RELEASE_PIVOT: Vec3 = Vec3::ZERO;
    const RELEASE_RAW: Vec3 = Vec3::new(10.0, 0.0, 0.0);
    const RELEASE_DT: f32 = 0.1;

    /// A camera with `pull` and `release` and no ease, in the close view (`tactical` false) or the tactical flag's view at
    /// `zoom`.
    fn releasing(pull: f32, release: f32, tactical: bool, zoom: f32) -> Camera {
        let mut cam = Camera {
            zoom,
            setting: zoom,
            tactical_view: tactical,
            pull,
            release,
            easing: None,
            ..Camera::default()
        };
        cam.update_collision_mode();
        cam
    }

    fn release_step(cam: &mut Camera, scene: Option<&Release>) -> Vec3 {
        cam.pull_in(scene.map(|s| s as &dyn Sweeps), RELEASE_RAW, RELEASE_PIVOT, RELEASE_DT)
    }

    fn close_to(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    /// `ReleasePullIn` (0x006C35A0, the byte +0x3C at 0x006C35AC): while a switch's ease runs the explore set-up has
    /// cleared +0x3C, and neither the pull nor its speed moves.
    #[test]
    fn release_pull_in_0x006c35a0_does_nothing_while_the_ease_runs() {
        let mut cam = pulling(2.0, 5.0, None);
        let scene = Release::new(false);
        cam.pull_in(Some(&scene), RELEASE_RAW, RELEASE_PIVOT, RELEASE_DT);
        assert_eq!((cam.pull, cam.release), (2.0, 5.0));
        assert!(scene.releases().is_empty());
    }

    /// `ReleasePullIn` (0x006C35BD, 1e-6 at 0x00B107FC): a pull at or under 1e-6 goes to `ClearPullIn` (0x006C2350), the
    /// pull and the speed both zeroed.
    #[test]
    fn release_pull_in_0x006c35a0_clears_a_pull_at_or_under_the_epsilon() {
        for pull in [PULL_EPSILON, 1e-7, 0.0] {
            let mut cam = releasing(pull, 5.0, false, 1.0);
            release_step(&mut cam, Some(&Release::new(false)));
            assert_eq!((cam.pull, cam.release), (0.0, 0.0), "pull {pull}");
        }
    }

    /// `ReleasePullIn` (0x006C35CE..0x006C360B): the pull goes out by min(speed, 15) dt (0x00C038E0), held at 0.
    #[test]
    fn release_pull_in_0x006c35a0_lets_out_by_the_capped_speed_never_below_zero() {
        let mut slow = releasing(2.0, 5.0, false, 1.0);
        release_step(&mut slow, Some(&Release::new(false)));
        assert!(close_to(slow.pull, 2.0 - 5.0 * RELEASE_DT));
        let mut fast = releasing(2.0, 100.0, false, 1.0);
        release_step(&mut fast, Some(&Release::new(false)));
        assert!(close_to(fast.pull, 2.0 - RELEASE_MAX * RELEASE_DT));
        let mut past = releasing(1.0, 50.0, false, 1.0);
        release_step(&mut past, Some(&Release::new(false)));
        assert_eq!(past.pull, 0.0);
        assert_eq!(RELEASE_MAX, 15.0);
    }

    /// `ReleasePullIn` (0x006C36CF..0x006C36F3): outside the band, in the close view and at the tactical end, the speed
    /// grows by 10 (0x00C038D8) a second.
    #[test]
    fn release_pull_in_0x006c35a0_speed_grows_by_the_gain_outside_the_band() {
        let mut close = releasing(2.0, 5.0, false, 1.0);
        release_step(&mut close, Some(&Release::new(false)));
        assert!(close_to(close.release, 5.0 + RELEASE_GAIN * RELEASE_DT));
        let mut tactical = releasing(2.0, 5.0, true, -1.0);
        release_step(&mut tactical, Some(&Release::new(false)));
        assert!(close_to(tactical.release, 5.0 + RELEASE_GAIN * RELEASE_DT));
        assert_eq!(RELEASE_GAIN, 10.0);
    }

    /// `ReleasePullIn` (mode 2 at 0x006C36C4, 0x00C038DC): in the band the gain is scaled by 30, 300 a second.
    #[test]
    fn release_pull_in_0x006c35a0_speed_grows_thirty_times_faster_in_the_band() {
        let mut band = releasing(2.0, 5.0, true, 0.0);
        release_step(&mut band, Some(&Release::new(false)));
        assert!(close_to(band.release, 5.0 + RELEASE_BAND * RELEASE_GAIN * RELEASE_DT));
        assert_eq!(RELEASE_BAND, 30.0);
    }

    /// `ReleasePullIn` (0x006C364A..0x006C36AC): in the close view the 0.25 m capsule (0x00AFF3E8) is swept under 0x1024
    /// from the camera's place (+0x70) to the orbit's place (+0x80) plus the orbit's way toward the pivot
    /// (`GetOrbitDirection` 0x006C31F0) times the new pull.
    #[test]
    fn release_pull_in_0x006c35a0_sweeps_from_the_camera_to_the_let_out_place() {
        let mut cam = releasing(2.0, 5.0, false, 1.0);
        let scene = Release::new(false);
        let camera = release_step(&mut cam, Some(&scene));
        let toward = Vec3::new(-1.0, 0.0, 0.0);
        assert_eq!(camera, RELEASE_RAW + toward * 2.0);
        assert_eq!(cam.placed, Some(camera));
        let out = 2.0 - 5.0 * RELEASE_DT;
        let swept = scene.releases();
        assert_eq!(swept.len(), 1);
        let (from, to, radius, mask) = swept[0];
        assert_eq!((from, radius, mask), (camera, PULL_RADIUS, PULL_MASK));
        assert!((to - (RELEASE_RAW + toward * out)).length() < 1e-5);
    }

    /// `ReleasePullIn` (0x006C36B1..0x006C36B7): a touch zeroes the speed and keeps the pull.
    #[test]
    fn release_pull_in_0x006c35a0_a_touch_holds_the_pull_and_zeroes_the_speed() {
        let mut cam = releasing(2.0, 5.0, false, 1.0);
        release_step(&mut cam, Some(&Release::new(true)));
        assert_eq!((cam.pull, cam.release), (2.0, 0.0));
    }

    /// `ReleasePullIn` (mode 1 only, 0x006C360D): in the band and the tactical view nothing is swept, and the pull lets
    /// out even where the scene is solid.
    #[test]
    fn release_pull_in_0x006c35a0_sweeps_only_in_the_close_view() {
        for zoom in [0.0, -1.0] {
            let mut cam = releasing(2.0, 5.0, true, zoom);
            let scene = Release::new(true);
            release_step(&mut cam, Some(&scene));
            assert!(scene.swept.borrow().is_empty(), "zoom {zoom}");
            assert!(close_to(cam.pull, 2.0 - 5.0 * RELEASE_DT), "zoom {zoom}");
        }
    }

    /// `ReleasePullIn` (the world at 0x006C3646): with none, nothing is swept and the pull lets out.
    #[test]
    fn release_pull_in_0x006c35a0_with_no_world_lets_out() {
        let mut cam = releasing(2.0, 5.0, false, 1.0);
        release_step(&mut cam, None);
        assert!(close_to(cam.pull, 2.0 - 5.0 * RELEASE_DT));
        assert!(close_to(cam.release, 5.0 + RELEASE_GAIN * RELEASE_DT));
    }

    /// `ReleasePullIn` (0x006C3617..0x006C3635): a let-out of 1e-6 or less (no speed) sweeps nothing; the pull is stored as
    /// it was worked out and the speed grows.
    #[test]
    fn release_pull_in_0x006c35a0_no_change_sweeps_nothing_and_the_speed_grows() {
        let mut cam = releasing(2.0, 0.0, false, 1.0);
        let scene = Release::new(true);
        release_step(&mut cam, Some(&scene));
        assert!(scene.releases().is_empty());
        assert_eq!(cam.pull, 2.0);
        assert!(close_to(cam.release, RELEASE_GAIN * RELEASE_DT));
    }

    /// A close-view camera with `pull` and `release`, a switch's ease running so the release (0x006C35A0) leaves both alone.
    fn pulling(pull: f32, release: f32, placed: Option<Vec3>) -> Camera {
        Camera {
            zoom: 1.0,
            pull,
            release,
            placed,
            easing: Some((Vec3::ZERO, 0.0, 1.0)),
            ..Camera::default()
        }
    }

    const PIVOT: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    const PLACE: Vec3 = Vec3::new(0.0, 10.0, 0.0);

    /// `ApplyPullInHit`: the want is the place's distance to the hit, at most the distance to the centre less 0.25, never
    /// under 0 (taken at once here, the pull being further in).
    #[test]
    fn the_pull_wanted_is_the_hits_distance_capped_short_of_the_centre() {
        let touch = |at: Vec3| Hit {
            touch: Some(at),
            clear: true,
        };
        let mut cam = pulling(9.9, 0.0, None);
        cam.pull_in(Some(&touch(Vec3::new(0.0, 7.0, 0.0))), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, 3.0);
        let mut cam = pulling(12.0, 0.0, None);
        cam.pull_in(Some(&touch(Vec3::new(0.0, -5.0, 0.0))), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, 10.0 - PULL_RADIUS);
        let mut cam = pulling(0.5, 0.0, None);
        cam.pull_in(
            Some(&touch(Vec3::new(0.0, 0.05, 0.0))),
            Vec3::new(0.0, 0.1, 0.0),
            PIVOT,
            0.1,
        );
        assert_eq!(cam.pull, 0.0);
    }

    /// `ApplyPullInHit`: a pulled place that would move the camera back against its look, more than 1e-3 m from where it
    /// was, changes nothing; a move along the look, or one within 1e-3 m, goes on.
    #[test]
    fn a_pull_that_would_move_the_camera_back_against_its_look_changes_nothing() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 7.0, 0.0)),
            clear: true,
        };
        let mut cam = pulling(1.0, 7.0, Some(Vec3::new(0.0, 5.0, 0.0)));
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!((cam.pull, cam.release), (1.0, 7.0));
        let mut cam = pulling(1.0, 7.0, Some(Vec3::new(0.0, 8.0, 0.0)));
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!((cam.pull, cam.release), (1.0 + PULL_IN * 0.1, 0.0));
        let mut cam = pulling(1.0, 7.0, Some(Vec3::new(0.0, 6.9995, 0.0)));
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!((cam.pull, cam.release), (1.0 + PULL_IN * 0.1, 0.0));
    }

    /// `ApplyPullInHit`: a want further in is eased toward at s_pullInRate (15 m/s, 0x00C038E4) a second while the ray from
    /// the eased place to the centre is clear, never past the want.
    #[test]
    fn a_nearer_want_is_eased_in_at_the_pull_rate_up_to_it() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 7.0, 0.0)),
            clear: true,
        };
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, PULL_IN * 0.1);
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, 3.0);
    }

    /// `ApplyPullInHit`: with the ray from the eased place to the centre blocked (0x00648DA0 false), the want is taken at once.
    #[test]
    fn a_blocked_ray_takes_the_want_at_once() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 7.0, 0.0)),
            clear: false,
        };
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, 3.0);
    }

    /// A pull-in scene touching at `touch` that keeps every ray it is asked (from, to, mask) and answers `clear`.
    struct Rays {
        touch: Vec3,
        clear: bool,
        asked: std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
    }
    impl Sweeps for Rays {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            Some(self.touch)
        }
        fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
            self.asked.borrow_mut().push((from, to, mask));
            self.clear
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    fn rays(clear: bool) -> Rays {
        Rays {
            touch: Vec3::new(0.0, 7.0, 0.0),
            clear,
            asked: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// `World::IsRayClear` (0x00648DA0) passes its caller's third argument to the scene's cast as the mask (0x00648E3B):
    /// `ApplyPullInHit` gives 0x1024 (0x006C3574), [`PULL_MASK`]. Its fourth argument, a radius of 0, never reaches the
    /// cast (0x00648E32), so the test is a plain ray: one ask, under the pull-in's mask.
    #[test]
    fn is_ray_clear_asks_the_ray_under_the_pull_masks() {
        let scene = rays(true);
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&scene), PLACE, PIVOT, 0.1);
        let asked = scene.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].2, PULL_MASK);
    }

    /// `ApplyPullInHit` casts from the eased place to the centre (0x006C357A-0x006C357E): the orbit's place pulled in by
    /// the eased pull, 15 m/s for 0.1 s, toward the pivot.
    #[test]
    fn is_ray_clear_runs_from_the_eased_place_to_the_pivot() {
        let scene = rays(true);
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&scene), PLACE, PIVOT, 0.1);
        let (from, to, _) = scene.asked.borrow()[0];
        assert_eq!(from, Vec3::new(0.0, PLACE.y - PULL_IN * 0.1, 0.0));
        assert_eq!(to, PIVOT);
    }

    /// `IsRayClear` is true only where the cast meets nothing (SETZ at 0x00648E51): clear, `ApplyPullInHit` keeps the eased
    /// pull; blocked, it takes the want at once, from the same ask.
    #[test]
    fn is_ray_clear_true_keeps_the_ease_and_false_takes_the_want() {
        for (clear, pull) in [(true, PULL_IN * 0.1), (false, 3.0)] {
            let scene = rays(clear);
            let mut cam = pulling(0.0, 0.0, None);
            cam.pull_in(Some(&scene), PLACE, PIVOT, 0.1);
            assert_eq!(cam.pull, pull, "clear {clear}");
        }
    }

    /// A pull-in scene that keeps every capsule sweep it is asked (from, to, radius, mask) and touches nowhere.
    struct Swept(std::cell::RefCell<Vec<(Vec3, Vec3, f32, u32)>>);
    impl Sweeps for Swept {
        fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
            self.0.borrow_mut().push((from, to, radius, mask));
            None
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    /// `UpdatePullIn` (0x006C3710) sweeps `World::SweepCapsuleNearest` (0x006490B0) from the pivot (`GetBehaviourCentre`
    /// 0x006C2950) to the orbit's place (+0x80), radius 0.25 and mask 0x1024, mode 0: the nearest hit is measured from
    /// the pivot.
    #[test]
    fn sweep_capsule_nearest_runs_from_the_pivot_to_the_place() {
        let scene = Swept(std::cell::RefCell::new(Vec::new()));
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&scene), PLACE, PIVOT, 0.1);
        assert_eq!(*scene.0.borrow(), vec![(PIVOT, PLACE, PULL_RADIUS, PULL_MASK)]);
    }

    /// `SweepCapsuleNearest` answers false where the capsule touches nothing (0x00649137), and `UpdatePullIn` then skips
    /// `ApplyPullInHit`: the pull and the release's speed are as they were.
    #[test]
    fn sweep_capsule_nearest_without_a_touch_leaves_the_pull() {
        let open = Hit {
            touch: None,
            clear: true,
        };
        let mut cam = pulling(2.0, 7.0, None);
        let eye = cam.pull_in(Some(&open), PLACE, PIVOT, 0.1);
        assert_eq!((cam.pull, cam.release), (2.0, 7.0));
        assert_eq!(eye, Vec3::new(0.0, 8.0, 0.0));
    }

    /// `UpdatePullIn` (0x006C3745): with no world nothing is swept or applied; the pull stays and the camera is the
    /// orbit's place moved by it.
    #[test]
    fn update_pull_in_0x006c3710_with_no_world_applies_nothing() {
        let mut cam = pulling(2.0, 7.0, None);
        let eye = cam.pull_in(None, PLACE, PIVOT, 0.1);
        assert_eq!((cam.pull, cam.release), (2.0, 7.0));
        assert_eq!(eye, Vec3::new(0.0, 8.0, 0.0));
    }

    /// `UpdatePullIn` (0x006C377D..0x006C378B): a hit goes to `ApplyPullInHit` with the frame's step, so a want further in
    /// than the pull is eased toward by 15 m/s times that step (the manager's step held to 0.15 s), and the release's
    /// speed is zeroed.
    #[test]
    fn update_pull_in_0x006c3710_hands_the_hit_and_the_step_to_apply_pull_in_hit() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 7.0, 0.0)),
            clear: true,
        };
        for (dt, step) in [(0.1, 0.1), (0.01, 0.01), (1.0, MANAGER_STEP)] {
            let mut cam = pulling(0.0, 7.0, None);
            cam.pull_in(Some(&hit), PLACE, PIVOT, dt);
            assert!((cam.pull - PULL_IN * step).abs() < 1e-5, "dt {dt}: {}", cam.pull);
            assert_eq!(cam.release, 0.0, "dt {dt}");
        }
        assert_eq!(PULL_IN, 15.0);
    }

    /// `UpdatePullIn` runs in the close view alone (mode 1 of `CameraRig::Update` 0x006C4C60): in the band and the
    /// tactical view no sweep from the pivot is made, and a scene that would touch pulls nothing.
    #[test]
    fn update_pull_in_0x006c3710_sweeps_only_in_the_close_view() {
        for zoom in [0.0, -1.0] {
            let scene = Swept(std::cell::RefCell::new(Vec::new()));
            let mut cam = Camera {
                tactical_view: true,
                zoom,
                setting: zoom,
                ..pulling(0.0, 0.0, None)
            };
            cam.update_collision_mode();
            cam.pull_in(Some(&scene), PLACE, PIVOT, 0.1);
            assert!(scene.0.borrow().is_empty(), "zoom {zoom}");
            let wall = Wall(Some(Vec3::new(0.0, 6.0, 0.0)));
            cam.pull_in(Some(&wall), PLACE, PIVOT, 0.1);
            assert_eq!(cam.pull, 0.0, "zoom {zoom}");
        }
    }

    /// `SweepCapsuleNearest`'s answer (the contact plus the normal times the radius, 0x00649316-0x00649364) is the touch
    /// `ApplyPullInHit` measures from the place, as it is: a touch 4 m from the place wants a pull of 4.
    #[test]
    fn sweep_capsule_nearests_point_is_the_touch_as_given() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 6.0, 0.0)),
            clear: false,
        };
        let mut cam = pulling(0.0, 0.0, None);
        cam.pull_in(Some(&hit), PLACE, PIVOT, 0.1);
        assert_eq!(cam.pull, 4.0);
    }

    /// `ApplyPullInHit`: a want at or out from the pull, or within 1e-6 of it, is taken at once, with no easing.
    #[test]
    fn a_want_further_out_is_taken_at_once() {
        let hit = Hit {
            touch: Some(Vec3::new(0.0, 7.0, 0.0)),
            clear: true,
        };
        for pull in [5.0, 3.0, 2.999_999_5] {
            let mut cam = pulling(pull, 0.0, None);
            cam.pull_in(Some(&hit), PLACE, PIVOT, 0.01);
            assert_eq!(cam.pull, 3.0, "from {pull}");
        }
    }

    /// `ApplyPullInHit`: every pull it sets, eased or taken, zeroes the release's speed (+0x38).
    #[test]
    fn a_pull_set_zeroes_the_release() {
        for (pull, clear) in [(0.0, true), (0.0, false), (5.0, true)] {
            let mut cam = pulling(pull, 7.0, None);
            cam.pull_in(
                Some(&Hit {
                    touch: Some(Vec3::new(0.0, 7.0, 0.0)),
                    clear,
                }),
                PLACE,
                PIVOT,
                0.1,
            );
            assert_eq!(cam.release, 0.0, "from {pull}, clear {clear}");
        }
    }

    /// `GetOrbitDirection` (0x006C31F0): the pull runs along the unit way from the place to the centre, (1, 0, 0) where they
    /// are 1e-3 m or less apart (`Vector3::Normalized` 0x00451A30).
    #[test]
    fn the_pull_runs_along_the_orbits_direction() {
        let open = Hit {
            touch: None,
            clear: true,
        };
        let mut cam = pulling(2.0, 0.0, None);
        assert_eq!(cam.pull_in(Some(&open), PLACE, PIVOT, 0.1), Vec3::new(0.0, 8.0, 0.0));
        let mut cam = pulling(1.0, 0.0, None);
        assert_eq!(
            cam.pull_in(Some(&open), Vec3::new(0.0, 0.0, 0.0005), PIVOT, 0.1),
            Vec3::new(1.0, 0.0, 0.0005)
        );
    }

    /// The camera's frame looks along the pivot: a point on the look-at axis is straight ahead, one to the camera's right is
    /// on the right.
    #[test]
    fn the_look_at_frame_has_forward_negative_and_right_positive() {
        let frame = Frame::looking_at(Vec3::new(0.0, -10.0, 0.0), Vec3::new(0.0, 0.0, 0.0));
        let ahead = frame.to_camera(Vec3::new(0.0, 0.0, 0.0));
        assert!(ahead.x.abs() < 1e-5 && ahead.y.abs() < 1e-5 && (ahead.z + 10.0).abs() < 1e-5);
        assert!(frame.to_camera(Vec3::new(1.0, 0.0, 0.0)).x > 0.0);
        assert!(frame.to_camera(Vec3::new(0.0, 0.0, 1.0)).y > 0.0);
    }

    #[test]
    fn the_roof_fade_eases_over_a_fifth_of_a_second_and_cuts_on_a_reset() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.1);
        assert!(fade.value > 0.0 && fade.value < 1.0);
        fade.follow(true, false, 0.2);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, true, 0.0);
        assert_eq!(fade.value, 1.0);
    }

    /// `GameModeController::Update` (0x00641F90) steps the roof fade by the frame's time (`SineFade::Advance` at 0x00641FFA)
    /// and keeps the value reached (+0xD0 := +0xBC, 0x00642005): eased, halfway at half the length, at its end after it,
    /// and stepped no further.
    #[test]
    fn game_mode_controller_update_0x00641f90_steps_the_roof_fade_by_the_frame() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        assert_eq!(fade.value, 1.0, "a fade with a length starts where it is");
        fade.step(0.25);
        assert!(fade.value < 1.0 && fade.value > 0.5);
        fade.step(0.25);
        assert!((fade.value - 0.5).abs() < 1e-6);
        fade.step(0.5);
        assert_eq!(fade.value, 0.0);
        fade.step(1.0);
        assert_eq!(fade.value, 0.0);
    }

    /// A fade halfway to 0 over 1 s, the camera above.
    fn halfway_down() -> RoofFade {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        fade.start(true, 1.0);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6);
        fade
    }

    /// `GameModeCutscene::Enter` (0x00692980) calls `ShowRoofsForScene(false)` (the CALL at 0x006929F4): as the cut's mode
    /// begins under a fade halfway down, the roofs are shown at once with no fade left to step, and the value the fade had
    /// is the one given back as the scene ends.
    #[test]
    fn enter_0x00692980_shows_the_roofs_at_once_and_keeps_the_value_for_the_leave() {
        let mut fade = halfway_down();
        let kept = fade.value;
        fade.update(true, true, false, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.step(0.25);
        assert_eq!(fade.value, 1.0, "no fade runs on");
        fade.show_roofs_for_scene(true);
        assert_eq!(fade.value, kept);
    }

    /// `ShowRoofsForScene(false)` (0x00640415-0x0064044A): the value is kept and the roofs are shown at once.
    #[test]
    fn show_roofs_for_scene_shows_the_roofs_at_once_as_a_scene_begins() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        fade.show_roofs_for_scene(false);
        assert_eq!(fade.value, 1.0);
    }

    /// `ShowRoofsForScene(true)` (0x006403F9-0x0064040F): the value kept as the scene began is given back at once, whatever
    /// the value was in between.
    #[test]
    fn show_roofs_for_scene_gives_back_the_kept_value_as_a_scene_ends() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.show_roofs_for_scene(false);
        fade.value = 0.7;
        fade.show_roofs_for_scene(true);
        assert_eq!(fade.value, 0.0);
        let mut fade = halfway_down();
        fade.show_roofs_for_scene(false);
        fade.show_roofs_for_scene(true);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// 0x00640435-0x0064044A: the fade is left stopped (length and time 0, +0xCC clear), so a fade under way is dropped:
    /// steps after either call leave the value where it is set.
    #[test]
    fn show_roofs_for_scene_drops_a_fade_under_way() {
        let mut fade = halfway_down();
        fade.show_roofs_for_scene(false);
        fade.step(0.25);
        assert_eq!(fade.value, 1.0);
        fade.show_roofs_for_scene(true);
        fade.step(10.0);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// The function writes no answer of the explore controller's (+0x9C): the camera still above after a restore starts no
    /// fade until the answer changes.
    #[test]
    fn show_roofs_for_scene_leaves_the_controllers_answer() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.show_roofs_for_scene(false);
        assert!(fade.above);
        fade.show_roofs_for_scene(true);
        assert!(fade.above);
        fade.follow(true, false, 0.1);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, false, 0.1);
        assert!(fade.value > 0.0 && fade.value < 1.0);
    }

    /// The callers' side (0x006913E0, 0x00692980 begin; 0x006910D0, 0x00692450 end): the roofs are shown as the scene
    /// begins, the explore controller's test (0x0076F5A0) is not made while it lasts (the dialog and cutscene modes'
    /// `UpdateCamera` is 0x006942C0), and the kept value is back at once as it ends.
    #[test]
    fn show_roofs_for_scene_is_called_at_a_scenes_edges_and_no_test_is_made_inside() {
        let mut fade = RoofFade::default();
        fade.update(false, true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        fade.update(true, true, false, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(true, false, false, 0.1);
        assert_eq!(fade.value, 1.0);
        assert!(fade.above);
        fade.update(true, false, false, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(false, true, false, 0.1);
        assert_eq!(fade.value, 0.0);
    }

    /// `GameModeCutscene::Leave` (0x00692450) asks for the view's reset before its `ShowRoofsForScene(true)`: the reset
    /// reaches the fade at the explore controller's next update, which sets it by the test's answer at once (0x0076F5A0
    /// with `immediate`), over the value given back.
    #[test]
    fn show_roofs_for_scene_is_followed_by_a_reset_asked_in_the_scene() {
        let mut fade = RoofFade::default();
        fade.update(true, true, false, 0.0);
        fade.update(true, true, true, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(false, true, false, 0.0);
        assert_eq!(fade.value, 0.0);
        assert!(fade.above);
    }

    /// `SineFade::Advance` (0x005CC4D0): a length of 0 or under, or NaN, never moves the fade.
    #[test]
    fn a_fade_without_a_length_does_not_advance() {
        for length in [0.0, -1.0, f32::NAN] {
            let mut fade = RoofFade::default();
            fade.start(true, length);
            fade.value = 0.5;
            fade.step(0.1);
            assert_eq!(fade.value, 0.5, "length {length}");
        }
    }

    /// `GameModeController::SetRoofFade` (0x00640250): a length above 0 leaves the value where it is and runs the fade
    /// (0x006402A9-0x006402BB); the first step moves it toward the end.
    #[test]
    fn set_roof_fade_with_a_length_keeps_the_value_and_runs() {
        let mut fade = RoofFade::default();
        fade.start(true, ROOF_FADE);
        assert_eq!(fade.value, 1.0);
        fade.step(ROOF_FADE / 2.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
    }

    /// `SetRoofFade`: `on` heads for 0 (0x00640266), off for 1 (0x00640288).
    #[test]
    fn set_roof_fade_heads_for_0_on_and_1_off() {
        let mut fade = RoofFade::default();
        fade.start(true, ROOF_FADE);
        fade.step(ROOF_FADE);
        assert_eq!(fade.value, 0.0);
        fade.start(false, ROOF_FADE);
        fade.step(ROOF_FADE);
        assert_eq!(fade.value, 1.0);
    }

    /// `SetRoofFade` starts from the value it has now (+0xB0 = +0xBC, 0x0064025C): a fade turned round midway eases
    /// from where it stood, not from the far end.
    #[test]
    fn set_roof_fade_starts_from_the_value_now() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(0.5);
        let midway = fade.value;
        assert!((midway - 0.5).abs() < 1e-6, "{midway}");
        fade.start(false, 1.0);
        fade.step(0.0);
        assert!((fade.value - midway).abs() < 1e-6, "{}", fade.value);
        fade.step(0.5);
        assert!((fade.value - 0.75).abs() < 1e-6, "{}", fade.value);
    }

    /// `SetRoofFade` sets the elapsed time back to 0 (+0xC4, 0x00640278 and 0x0064029A): a fade started again after it
    /// ended runs its whole length again.
    #[test]
    fn set_roof_fade_restarts_the_elapsed_time() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(1.0);
        assert_eq!(fade.value, 0.0);
        fade.start(false, 1.0);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// `SetRoofFade`: a length of 0 or a negative one lands the value on the end at once (0x006402CB-0x006402D1).
    #[test]
    fn set_roof_fade_without_a_length_lands_on_the_end_at_once() {
        for length in [0.0, -1.0] {
            let mut fade = RoofFade::default();
            fade.start(true, length);
            assert_eq!(fade.value, 0.0, "on, length {length}");
            fade.start(false, length);
            assert_eq!(fade.value, 1.0, "off, length {length}");
        }
    }

    /// The caller `UpdateRoofFade` (0x0076F5A0) passes a length of 0 when immediate: on a reset the fade is on its end in
    /// the same update, even with no time passed.
    #[test]
    fn update_roof_fade_on_a_reset_lands_at_once() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5BD-0x0076F5F0): with the state clear and the camera now above the cutoff, the fade is
    /// started toward 0 from the value it has, not jumped, and the state is set.
    #[test]
    fn update_roof_fade_rising_above_starts_a_fade_toward_0() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        assert!(fade.above);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, false, ROOF_FADE);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5FD-0x0076F633): with the state set and the camera no longer above, the fade is started
    /// toward 1 from the value it has, and the state is cleared.
    #[test]
    fn update_roof_fade_dropping_below_starts_a_fade_toward_1() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.follow(false, false, 0.0);
        assert!(!fade.above);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, false, ROOF_FADE);
        assert_eq!(fade.value, 1.0);
    }

    /// `UpdateRoofFade` (0x0076F5C8, 0x0076F608, 0x0076F615): not immediate and the answer as the state already holds,
    /// `SetRoofFade` is not called; the value is left where it stands.
    #[test]
    fn update_roof_fade_with_the_answer_unchanged_starts_nothing() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.value = 0.4;
        fade.follow(true, false, 0.1);
        assert!(fade.above);
        assert_eq!(fade.value, 0.4);

        let mut fade = RoofFade {
            value: 0.4,
            ..RoofFade::default()
        };
        fade.follow(false, false, 0.1);
        assert!(!fade.above);
        assert_eq!(fade.value, 0.4);
    }

    /// `UpdateRoofFade` immediate (0x0076F5B5-0x0076F5B9, 0x0076F5C6): above the cutoff, whatever the state, the value is
    /// 0 at once and the state set.
    #[test]
    fn update_roof_fade_immediate_above_lands_on_0_whatever_the_state() {
        for was_above in [false, true] {
            let mut fade = RoofFade::default();
            if was_above {
                fade.follow(true, true, 0.0);
            }
            fade.value = 0.5;
            fade.follow(true, true, 0.0);
            assert!(fade.above, "was above {was_above}");
            assert_eq!(fade.value, 0.0, "was above {was_above}");
        }
    }

    /// `UpdateRoofFade` immediate (0x0076F606, 0x0076F617-0x0076F633): not above, whatever the state, the value is 1 at
    /// once and the state cleared.
    #[test]
    fn update_roof_fade_immediate_below_lands_on_1_whatever_the_state() {
        for was_above in [false, true] {
            let mut fade = RoofFade::default();
            if was_above {
                fade.follow(true, true, 0.0);
            }
            fade.value = 0.5;
            fade.follow(false, true, 0.0);
            assert!(!fade.above, "was above {was_above}");
            assert_eq!(fade.value, 1.0, "was above {was_above}");
        }
    }

    /// `UpdateRoofFade` (0x0076F5A1): a fade started without immediate runs the 0.2 s at 0x00C0E040, its end reached at
    /// that length and not before.
    #[test]
    fn update_roof_fade_runs_over_roof_fade() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        fade.follow(true, false, ROOF_FADE * 0.9);
        assert!(fade.value > 0.0, "{}", fade.value);
        fade.follow(true, false, ROOF_FADE);
        assert_eq!(fade.value, 0.0);
    }

    /// `SineFade::Advance`: once the elapsed time has reached the length, a further advance changes nothing.
    #[test]
    fn a_finished_fade_does_not_advance_again() {
        let mut fade = RoofFade::default();
        fade.start(true, 0.2);
        fade.step(0.5);
        assert_eq!(fade.value, 0.0);
        fade.value = 0.3;
        fade.step(0.1);
        assert_eq!(fade.value, 0.3);
    }

    /// `SineFade::Advance`: the elapsed time grows by each dt and stops at the length (0x005CC4EE-0x005CC50F).
    #[test]
    fn a_fade_adds_up_its_steps_up_to_the_length() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(0.25);
        fade.step(0.25);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
        fade.step(10.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `SineFade::Advance` through `SineEase` (0x005CBC90): from + (to - from)(sin(pi t - pi/2) + 1)/2, t elapsed over
    /// length: the start at t 0, the midpoint at a half, slower than a line early on.
    #[test]
    fn a_fade_follows_the_sine_ease() {
        let mut fade = RoofFade::default();
        fade.start(true, 2.0);
        fade.step(0.0);
        assert!((fade.value - 1.0).abs() < 1e-6, "{}", fade.value);
        fade.step(0.5);
        let expected = 1.0 - (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        assert!((fade.value - expected).abs() < 1e-6, "{}", fade.value);
        assert!(fade.value > 0.75);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// `SineFade::Advance`: the step that reaches the length lands on `to` exactly and ends the fade (0x005CC523-0x005CC533);
    /// one short of it keeps going.
    #[test]
    fn a_fade_lands_on_its_end_and_stops() {
        let mut fade = RoofFade {
            value: 0.25,
            ..RoofFade::default()
        };
        fade.start(false, 0.2);
        fade.step(0.1);
        let midway = fade.value;
        assert!(midway > 0.25 && midway < 1.0);
        fade.step(0.15);
        assert_eq!(fade.value, 1.0);
        fade.value = 0.6;
        fade.step(0.1);
        assert_eq!(fade.value, 0.6);
    }

    /// The height ramp is a `SineFade` of `StepFocusEase` (0x0076FB60): its `to` is the camera's height when it steps,
    /// and it lands there and stops on reaching its length.
    #[test]
    fn the_height_ramp_is_a_sine_fade_to_the_cameras_height() {
        let mut cam = Camera {
            height: 2.0,
            height_ramp: Some((1.0, 0.0, 1.0)),
            ..Camera::default()
        };
        let half = cam.step_height_ramp(0.5);
        assert!((half - 1.5).abs() < 1e-6, "{half}");
        cam.height = 3.0;
        assert_eq!(cam.step_height_ramp(0.5), 3.0);
        assert_eq!(cam.height_ramp, None);
    }

    /// `StepFocusEase` (0x0076FB6C-0x0076FB8A): the creature's place is copied into the ease's end before each step, so
    /// the ease heads for where the creature is at that step, not where it was when the ease began.
    #[test]
    fn step_focus_ease_heads_for_the_creatures_place_at_each_step() {
        let mut cam = Camera {
            easing: Some((Vec3::ZERO, 0.0, 1.0)),
            ..Camera::default()
        };
        cam.step_ease(Vec3::new(10.0, 0.0, 0.0), 0.5);
        let at = cam.step_ease(Vec3::new(0.0, 0.0, 0.0), 0.25).expect("the ease runs");
        assert_eq!(at, Vec3::ZERO);
    }

    /// `StepFocusEase` (0x0076FB8A): the ease is advanced by dt, the place the sine-eased mix of where it began and the
    /// creature's.
    #[test]
    fn step_focus_ease_advances_the_ease_by_dt() {
        let from = Vec3::new(2.0, 0.0, 0.0);
        let mut cam = Camera {
            easing: Some((from, 0.0, 2.0)),
            ..Camera::default()
        };
        let at = cam.step_ease(Vec3::new(6.0, 4.0, 0.0), 1.0).expect("the ease runs");
        assert!((at - Vec3::new(4.0, 2.0, 0.0)).length() < 1e-5, "{at:?}");
        assert_eq!(cam.easing.map(|e| e.1), Some(1.0));
    }

    /// `StepFocusEase` (0x0076FB8F-0x0076FB92): the ramp's end is the camera's height at each step; a height that changes
    /// during the ramp is what it heads for.
    #[test]
    fn step_focus_ease_ramps_toward_the_cameras_height_now() {
        let mut cam = Camera {
            height: 5.0,
            height_ramp: Some((1.0, 0.0, 1.0)),
            ..Camera::default()
        };
        cam.step_height_ramp(0.25);
        cam.height = 3.0;
        let half = cam.step_height_ramp(0.25);
        assert!((half - 2.0).abs() < 1e-6, "{half}");
    }

    /// `StepFocusEase` (0x0076FBA5, `SineFade::Advance`): the ramp follows the sine curve, lands on the camera's height
    /// at its length and stops; with none running the pivot's height is the camera's.
    #[test]
    fn step_focus_ease_ramp_follows_the_sine_and_lands_at_its_length() {
        let mut cam = Camera {
            height: 2.0,
            height_ramp: Some((0.0, 0.0, 1.0)),
            ..Camera::default()
        };
        let quarter = cam.step_height_ramp(0.25);
        let want = 2.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        assert!((quarter - want).abs() < 1e-5, "{quarter}");
        assert_eq!(cam.step_height_ramp(0.75), 2.0);
        assert_eq!(cam.height_ramp, None);
        cam.height = 4.0;
        assert_eq!(cam.step_height_ramp(0.1), 4.0);
    }

    /// `StepFocusEase` steps two separate records (+0x130 and +0x190): stepping the ease leaves the ramp as it was, and
    /// stepping the ramp leaves the ease.
    #[test]
    fn step_focus_ease_the_ease_and_the_ramp_are_independent() {
        let mut cam = Camera {
            height: 2.0,
            easing: Some((Vec3::ZERO, 0.0, 1.0)),
            height_ramp: Some((0.0, 0.0, 1.0)),
            ..Camera::default()
        };
        cam.step_ease(Vec3::new(4.0, 0.0, 0.0), 0.5);
        assert_eq!(cam.height_ramp, Some((0.0, 0.0, 1.0)));
        let easing = cam.easing;
        let eased_at = cam.eased_at;
        cam.step_height_ramp(0.5);
        assert_eq!(cam.easing, easing);
        assert_eq!(cam.eased_at, eased_at);
    }

    /// A scene that is solid or empty everywhere (what the tactical view's clearance asks).
    struct Solid(bool);
    impl Sweeps for Solid {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            None
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            !self.0
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            !self.0
        }
    }

    fn tactical_zoom() -> Camera {
        Camera {
            zoom: -1.0,
            setting: -1.0,
            tactical_view: true,
            collision_mode: CollisionMode::Tactical,
            focus: Some(Vec3::ZERO),
            ..Camera::default()
        }
    }

    /// A scene whose rays are clear and whose spheres answer `meets` (met: not clear), recording each sphere asked.
    struct Spheres {
        meets: bool,
        asked: std::cell::RefCell<Vec<(Vec3, f32, u32)>>,
    }
    impl Spheres {
        fn new(meets: bool) -> Self {
            Spheres {
                meets,
                asked: std::cell::RefCell::new(Vec::new()),
            }
        }
    }
    impl Sweeps for Spheres {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            None
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            true
        }
        fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
            self.asked.borrow_mut().push((at, radius, mask));
            !self.meets
        }
    }

    /// The tactical camera's place at the far radius (`IsTacticalViewClear` 0x0076F380's `GetOrbitPlace` 0x006C3270).
    fn far_place(cam: &Camera) -> Vec3 {
        cam.focus.unwrap()
            + Vec3::new(0.0, 0.0, cam.get_pivot_offset())
            + from_spherical(FAR_RADIUS, cam.yaw, cam.far_pitch)
    }

    /// A scene clear to a sphere of up to `PULL_RADIUS` and met by any larger one, its rays answering `rays_clear`.
    struct Narrow {
        rays_clear: bool,
    }
    impl Sweeps for Narrow {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            None
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            self.rays_clear
        }
        fn sphere_clear(&self, _: Vec3, radius: f32, _: u32) -> bool {
            radius <= PULL_RADIUS
        }
    }

    /// `ReleaseBlockedTactical` (0x0076FBC3-0x0076FBCA): a view not blocked is not tested and its setting not touched,
    /// even where the wide test would pass.
    #[test]
    fn release_blocked_tactical_not_blocked_does_nothing() {
        let mut cam = Camera {
            setting: 0.5,
            ..tactical_zoom()
        };
        cam.release_blocked_tactical(Some(&Solid(false)));
        assert_eq!((cam.setting, cam.view_blocked), (0.5, false));
        let scene = Spheres::new(false);
        cam.release_blocked_tactical(Some(&scene));
        assert!(scene.asked.borrow().is_empty());
    }

    /// `ReleaseBlockedTactical` (0x0076FBD5): blocked and the wide test failing, the view stays blocked and the setting
    /// where it was.
    #[test]
    fn release_blocked_tactical_stays_blocked_while_the_test_fails() {
        let mut cam = Camera {
            setting: 0.5,
            view_blocked: true,
            ..tactical_zoom()
        };
        cam.release_blocked_tactical(Some(&Solid(true)));
        assert_eq!((cam.setting, cam.view_blocked), (0.5, true));
    }

    /// `ReleaseBlockedTactical` (0x0076FBD7-0x0076FBE1): blocked and the wide test passing, the flag is cleared and the
    /// setting goes to the zoom's tactical end, -1 (+0x64).
    #[test]
    fn release_blocked_tactical_lets_go_to_the_tactical_end_once_clear() {
        let mut cam = Camera {
            setting: 0.5,
            view_blocked: true,
            ..tactical_zoom()
        };
        cam.release_blocked_tactical(Some(&Solid(false)));
        assert_eq!((cam.setting, cam.view_blocked), (-1.0, false));
    }

    /// `ReleaseBlockedTactical` pushes 1 (0x0076FBCC): the test is the wide one, so a place clear only to the 0.25 m
    /// sphere, or with the ray to the pivot met, does not release the view.
    #[test]
    fn release_blocked_tactical_asks_the_wide_test() {
        for rays_clear in [true, false] {
            let scene = Narrow { rays_clear };
            let mut cam = Camera {
                setting: 0.5,
                view_blocked: true,
                ..tactical_zoom()
            };
            assert!(cam.tactical_view_clear(Some(&scene), false), "rays {rays_clear}");
            cam.release_blocked_tactical(Some(&scene));
            assert_eq!((cam.setting, cam.view_blocked), (0.5, true), "rays {rays_clear}");
        }
        let scene = Spheres::new(false);
        let mut cam = Camera {
            view_blocked: true,
            ..tactical_zoom()
        };
        cam.release_blocked_tactical(Some(&scene));
        assert_eq!(
            scene.asked.borrow().as_slice(),
            &[(far_place(&cam), WIDE_SCALE * PULL_RADIUS, PULL_MASK)]
        );
    }

    /// `IsTacticalViewClear` (0x0076F380) counts a level of rooms clear: a blocked view there is released whatever the
    /// scene holds.
    #[test]
    fn release_blocked_tactical_in_a_level_of_rooms_lets_go() {
        let mut cam = Camera {
            setting: 0.5,
            view_blocked: true,
            room_level: true,
            ..tactical_zoom()
        };
        cam.release_blocked_tactical(Some(&Solid(true)));
        assert_eq!((cam.setting, cam.view_blocked), (-1.0, false));
    }

    /// `CameraRig::IsSphereClear` (0x006C28B0) not wide: one sphere of 0.25 m (0x00AFF3E8) at the place it is given, under
    /// 0x1024 (0x006C28FB).
    #[test]
    fn is_sphere_clear_0x006c28b0_asks_a_quarter_metre_sphere_under_0x1024() {
        let scene = Spheres::new(false);
        let cam = Camera {
            yaw: 0.5,
            far_pitch: 0.8,
            ..tactical_zoom()
        };
        assert!(cam.tactical_view_clear(Some(&scene), false));
        assert_eq!(*scene.asked.borrow(), vec![(far_place(&cam), PULL_RADIUS, PULL_MASK)]);
        assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
    }

    /// `CameraRig::IsSphereClear` (0x006C28B0) wide: the radius is the wide scale (10.0 at 0x00C038F0) times 0.25, 2.5 m, under
    /// the same mask.
    #[test]
    fn is_sphere_clear_0x006c28b0_wide_is_ten_times_the_radius() {
        let scene = Spheres::new(false);
        let cam = Camera {
            yaw: 0.5,
            far_pitch: 0.8,
            ..tactical_zoom()
        };
        assert!(cam.tactical_view_clear(Some(&scene), true));
        assert_eq!(
            *scene.asked.borrow(),
            vec![(far_place(&cam), WIDE_SCALE * PULL_RADIUS, PULL_MASK)]
        );
        assert_eq!(WIDE_SCALE * PULL_RADIUS, 2.5);
    }

    /// `CameraRig::IsSphereClear` (0x006C28B0, SETZ at 0x006C2915): a sphere that meets something is not clear, wide or not,
    /// and the pan's test (`PanClearsLevel` 0x0076F420) asks the same 0.25 m sphere.
    #[test]
    fn is_sphere_clear_0x006c28b0_a_sphere_that_meets_something_is_not_clear() {
        let cam = tactical_zoom();
        assert!(!cam.tactical_view_clear(Some(&Spheres::new(true)), false));
        assert!(!cam.tactical_view_clear(Some(&Spheres::new(true)), true));
        assert!(cam.tactical_view_clear(Some(&Spheres::new(false)), true));
        assert_eq!(CLEAR_RADIUS, PULL_RADIUS);
    }

    /// `CameraRig::IsSphereClear` (0x006C28B0, the JZ at 0x006C28CA): with no world nothing is asked and the place is clear,
    /// so neither the tactical view's test fails nor the orbit's place is flagged in the level.
    #[test]
    fn is_sphere_clear_0x006c28b0_with_no_world_is_clear() {
        let cam = tactical_zoom();
        assert!(cam.tactical_view_clear(None, false));
        assert!(cam.tactical_view_clear(None, true));
        let mut pulled = tactical_zoom();
        pulled.pull_in(None, Vec3::new(1.0, 2.0, 20.0), Vec3::ZERO, 1.0 / 60.0);
        assert!(!pulled.zoom_blocked);
    }

    /// `CameraRig::GetBehaviourCentre` (0x006C2950, the ADDPS at 0x006C2992): the orbit's centre is the followed point plus
    /// the behaviour's offset, lane by lane: the focus raised by the pivot's height in z, which the tactical test orbits at
    /// the far radius and casts its ray back to.
    #[test]
    fn get_behaviour_centre_0x006c2950_is_the_focus_plus_the_offset() {
        struct Asked(std::cell::RefCell<(Vec<Vec3>, Vec<(Vec3, Vec3)>)>);
        impl Sweeps for Asked {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                None
            }
            fn ray_clear(&self, from: Vec3, to: Vec3, _: u32) -> bool {
                self.0.borrow_mut().1.push((from, to));
                true
            }
            fn sphere_clear(&self, at: Vec3, _: f32, _: u32) -> bool {
                self.0.borrow_mut().0.push(at);
                true
            }
        }
        let focus = Vec3::new(3.0, -4.0, 2.0);
        let cam = Camera {
            focus: Some(focus),
            ..tactical_zoom()
        };
        let scene = Asked(std::cell::RefCell::new((Vec::new(), Vec::new())));
        assert!(cam.tactical_view_clear(Some(&scene), true));
        let centre = focus + Vec3::new(0.0, 0.0, cam.get_pivot_offset());
        let place = centre + from_spherical(FAR_RADIUS, cam.yaw, cam.far_pitch);
        let (spheres, rays) = scene.0.into_inner();
        assert_eq!(spheres, vec![place]);
        assert_eq!(rays, vec![(place, centre)]);
    }

    /// `CameraRig::GetOrbitPlace` (0x006C3270): the centre plus `OrbitFarOffset`'s (0x006C29D0) radius +0x4C, the far
    /// radius, at any zoom, not the orbit's blended radius.
    #[test]
    fn get_orbit_place_0x006c3270_is_at_the_far_radius_whatever_the_zoom() {
        let pivot = Vec3::new(1.0, 2.0, 3.0);
        for zoom in [1.0, 0.0, -1.0] {
            let cam = Camera {
                zoom,
                setting: zoom,
                yaw: 0.3,
                far_pitch: 1.0,
                ..Camera::default()
            };
            let place = cam.get_orbit_place(pivot);
            assert!((place.distance(pivot) - FAR_RADIUS).abs() < 1e-4);
            assert!(near(place, pivot + from_spherical(FAR_RADIUS, 0.3, 1.0)));
        }
        assert_eq!(FAR_RADIUS, 20.0);
    }

    /// `OrbitFarOffset`'s yaw (+0x18, 0x006C29D9) through `FromSpherical` (0x004D4990): from +x toward +y, the far pitch
    /// from straight above.
    #[test]
    fn get_orbit_place_0x006c3270_turns_by_the_yaw_from_x_toward_y() {
        let flat = std::f32::consts::FRAC_PI_2;
        let at = |yaw: f32| {
            Camera {
                yaw,
                far_pitch: flat,
                ..Camera::default()
            }
            .get_orbit_place(Vec3::ZERO)
        };
        assert!(near(at(0.0), Vec3::new(20.0, 0.0, 0.0)));
        assert!(near(at(flat), Vec3::new(0.0, 20.0, 0.0)));
        let above = Camera {
            far_pitch: 0.0,
            ..Camera::default()
        };
        assert!(near(above.get_orbit_place(Vec3::ZERO), Vec3::new(0.0, 0.0, 20.0)));
    }

    /// `OrbitFarOffset`'s pitch is the rig's +0x50 (0x006C29DF), which `UpdateOrbit` (0x006C2C20) never writes (its stores
    /// are +0x18, +0x1C, +0x20 and the record's +0x38): the mouse's tilt moves the orbit's pitch and leaves the far place
    /// where it was.
    #[test]
    fn get_orbit_place_0x006c3270_ignores_the_mouse_tilt() {
        let mut cam = Camera::default();
        let before = cam.get_orbit_place(Vec3::ZERO);
        let (pitch, far) = (cam.pitch, cam.far_pitch);
        for _ in 0..10 {
            cam.orbit_frame(0.0, 5.0, 1.0 / 60.0);
        }
        assert_ne!(cam.pitch, pitch);
        assert_eq!(cam.far_pitch, far);
        assert_eq!(cam.get_orbit_place(Vec3::ZERO), before);
    }

    /// `UpdatePitch` (0x0076F1B0) with no kept pitch hands `SetPitch` 45 degrees: the far pitch is 45 even in the band,
    /// where the orbit's mode 1 blends the pitch it shows toward the close pitch.
    #[test]
    fn get_orbit_place_0x006c3270_far_pitch_is_45_once_no_pitch_is_kept() {
        let mut tactical = tactical_zoom();
        tactical.update_pitch(-1.0, 1.0 / 60.0);
        assert_eq!(tactical.far_pitch, degrees_to_radians(TACTICAL_PITCH));
        let mut band = Camera {
            zoom: 0.0,
            setting: 0.0,
            pitch_kept: None,
            ..Camera::default()
        };
        band.update_pitch(0.0, 1.0 / 60.0);
        assert_eq!(band.far_pitch, degrees_to_radians(TACTICAL_PITCH));
        assert!((band.pitch - band.far_pitch).abs() > 0.1);
        assert!(near(
            band.get_orbit_place(Vec3::ZERO),
            from_spherical(FAR_RADIUS, band.yaw, degrees_to_radians(TACTICAL_PITCH))
        ));
    }

    /// `UpdatePitch` (0x0076F1B0) in the band with a close pitch kept hands `SetPitch` the blend of the kept pitch and 45
    /// degrees, t = (0.5 - zoom) / 1.5: that blend is the far pitch.
    #[test]
    fn get_orbit_place_0x006c3270_far_pitch_is_the_kept_blend_in_the_band() {
        let mut cam = Camera {
            zoom: 0.0,
            setting: 0.0,
            pitch_kept: Some(70.0),
            ..Camera::default()
        };
        cam.update_pitch(0.0, 1.0 / 60.0);
        let t = (CLOSE_VIEW_ZOOM - 0.0) / (CLOSE_VIEW_ZOOM + 1.0);
        let blend = degrees_to_radians((1.0 - t) * 70.0 + TACTICAL_PITCH * t);
        assert!((cam.far_pitch - blend).abs() < 1e-6);
        assert_eq!(cam.far_pitch, cam.pitch);
    }

    /// A reset behind a new creature (`SetPitchFromZoom` 0x0076F550 to `SetPitch`): the far pitch is lerp(45, the close
    /// pitch, the setting's normalised zoom), whatever the mouse left.
    #[test]
    fn get_orbit_place_0x006c3270_far_pitch_after_a_reset_is_from_the_setting() {
        let mut cam = Camera {
            setting: 0.0,
            far_pitch: 0.2,
            pitch: 0.3,
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.8, &[]);
        let want = degrees_to_radians(0.5 * TACTICAL_PITCH + 0.5 * RESET_PITCH);
        assert!((cam.far_pitch - want).abs() < 1e-6);
    }

    /// `IsTacticalViewClear` (0x0076F380): its sphere (0x0076F3BB) and its wide ray (0x0076F404) are at `GetOrbitPlace`'s
    /// place about the pivot, at the far pitch and not the orbit's pitch, the ray ending at the pivot.
    #[test]
    fn get_orbit_place_0x006c3270_is_where_the_tactical_test_looks() {
        struct Asked(std::cell::RefCell<(Vec<Vec3>, Vec<(Vec3, Vec3)>)>);
        impl Sweeps for Asked {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                None
            }
            fn ray_clear(&self, from: Vec3, to: Vec3, _: u32) -> bool {
                self.0.borrow_mut().1.push((from, to));
                true
            }
            fn sphere_clear(&self, at: Vec3, _: f32, _: u32) -> bool {
                self.0.borrow_mut().0.push(at);
                true
            }
        }
        let cam = Camera {
            yaw: 1.2,
            pitch: 0.4,
            far_pitch: 0.9,
            focus: Some(Vec3::new(5.0, 6.0, 0.0)),
            ..tactical_zoom()
        };
        let scene = Asked(std::cell::RefCell::new((Vec::new(), Vec::new())));
        assert!(cam.tactical_view_clear(Some(&scene), true));
        let pivot = Vec3::new(5.0, 6.0, cam.get_pivot_offset());
        let place = cam.get_orbit_place(pivot);
        assert!(near(place, pivot + from_spherical(FAR_RADIUS, 1.2, 0.9)));
        let (spheres, rays) = scene.0.into_inner();
        assert_eq!(spheres, vec![place]);
        assert_eq!(rays, vec![(place, pivot)]);
    }

    /// A scene whose spheres answer `sphere` (clear or not) and whose rays answer `ray`, recording what is asked.
    struct Probe {
        sphere: bool,
        ray: bool,
        spheres: std::cell::RefCell<Vec<(Vec3, f32, u32)>>,
        rays: std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
    }
    impl Probe {
        fn new(sphere: bool, ray: bool) -> Self {
            Probe {
                sphere,
                ray,
                spheres: std::cell::RefCell::new(Vec::new()),
                rays: std::cell::RefCell::new(Vec::new()),
            }
        }
    }
    impl Sweeps for Probe {
        fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
            None
        }
        fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
            self.rays.borrow_mut().push((from, to, mask));
            self.ray
        }
        fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
            self.spheres.borrow_mut().push((at, radius, mask));
            self.sphere
        }
    }

    /// `IsTacticalViewClear` (0x0076F38D): in a level of rooms (+0x9D) it answers clear before any test, narrow or wide.
    #[test]
    fn is_tactical_view_clear_0x0076f380_a_level_of_rooms_is_clear() {
        let cam = Camera {
            room_level: true,
            ..tactical_zoom()
        };
        for wide in [false, true] {
            let scene = Probe::new(false, false);
            assert!(cam.tactical_view_clear(Some(&scene), wide), "wide {wide}");
            assert!(scene.spheres.borrow().is_empty() && scene.rays.borrow().is_empty());
        }
    }

    /// `IsTacticalViewClear` (0x0076F3AA, `GetOrbitPlace` 0x006C3270): the sphere is at the pivot plus the far radius at
    /// the yaw and the far pitch, whatever the zoom and the mouse's pitch.
    #[test]
    fn is_tactical_view_clear_0x0076f380_tests_the_far_orbit_place() {
        for zoom in [1.0, 0.0, -1.0] {
            let cam = Camera {
                zoom,
                setting: zoom,
                yaw: 0.7,
                pitch: 0.3,
                far_pitch: 1.1,
                focus: Some(Vec3::new(2.0, -3.0, 1.0)),
                ..Camera::default()
            };
            let scene = Probe::new(true, true);
            cam.tactical_view_clear(Some(&scene), false);
            let pivot = Vec3::new(2.0, -3.0, 1.0 + cam.get_pivot_offset());
            let at = scene.spheres.borrow()[0].0;
            assert!(
                near(at, pivot + from_spherical(FAR_RADIUS, 0.7, 1.1)),
                "zoom {zoom}: {at:?}"
            );
        }
    }

    /// `IsTacticalViewClear` with `wide` false: one sphere of 0.25 m under 0x1024 (`IsSphereClear` 0x006C28B0), the answer
    /// its clearness, and no ray (0x0076F3D1).
    #[test]
    fn is_tactical_view_clear_0x0076f380_the_narrow_test_is_the_small_sphere_alone() {
        for sphere in [true, false] {
            let scene = Probe::new(sphere, false);
            assert_eq!(tactical_zoom().tactical_view_clear(Some(&scene), false), sphere);
            let spheres = scene.spheres.borrow();
            assert_eq!(spheres.len(), 1);
            assert_eq!((spheres[0].1, spheres[0].2), (PULL_RADIUS, PULL_MASK));
            assert!(scene.rays.borrow().is_empty());
        }
        assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
    }

    /// `IsSphereClear` (0x006C28DB..0x006C28E7) with `wide`: the radius is s_wideRadiusScale (10) times 0.25, the mask
    /// still 0x1024.
    #[test]
    fn is_tactical_view_clear_0x0076f380_the_wide_sphere_is_ten_times_as_big() {
        let scene = Probe::new(true, true);
        tactical_zoom().tactical_view_clear(Some(&scene), true);
        let spheres = scene.spheres.borrow();
        assert_eq!((spheres[0].1, spheres[0].2), (WIDE_SCALE * PULL_RADIUS, PULL_MASK));
        assert_eq!(WIDE_SCALE * PULL_RADIUS, 2.5);
    }

    /// `IsTacticalViewClear` (0x0076F3C2): a sphere that meets something is not clear, and the wide ray is not cast.
    #[test]
    fn is_tactical_view_clear_0x0076f380_a_met_sphere_casts_no_ray() {
        let scene = Probe::new(false, true);
        assert!(!tactical_zoom().tactical_view_clear(Some(&scene), true));
        assert!(scene.rays.borrow().is_empty());
    }

    /// `IsTacticalViewClear` (0x0076F3D3..0x0076F40B): with the wide sphere clear, the ray from the place to the focus plus
    /// the pivot offset under 0x20 decides.
    #[test]
    fn is_tactical_view_clear_0x0076f380_the_wide_test_needs_the_ray_clear() {
        let cam = Camera {
            focus: Some(Vec3::new(4.0, 1.0, 2.0)),
            ..tactical_zoom()
        };
        let pivot = Vec3::new(4.0, 1.0, 2.0 + cam.get_pivot_offset());
        for ray in [true, false] {
            let scene = Probe::new(true, ray);
            assert_eq!(cam.tactical_view_clear(Some(&scene), true), ray);
            let place = scene.spheres.borrow()[0].0;
            assert_eq!(*scene.rays.borrow(), vec![(place, pivot, TACTICAL_RAY_MASK)]);
        }
        assert_eq!(TACTICAL_RAY_MASK, 0x20);
    }

    /// `IsSphereClear` (0x006C28CA): with no world it answers clear, narrow and wide.
    #[test]
    fn is_tactical_view_clear_0x0076f380_no_world_is_clear() {
        for wide in [false, true] {
            assert!(tactical_zoom().tactical_view_clear(None, wide), "wide {wide}");
        }
    }

    /// `ReleaseBlockedTactical` (0x0076FBCC) asks the wide test: a clear sphere with the ray blocked keeps the view
    /// blocked, and only both clear let it go.
    #[test]
    fn release_blocked_tactical_0x0076fbc0_asks_the_wide_test_with_its_ray() {
        let blocked = || Camera {
            view_blocked: true,
            setting: CLOSE_VIEW_ZOOM,
            ..tactical_zoom()
        };
        let mut cam = blocked();
        cam.release_blocked_tactical(Some(&Probe::new(true, false)));
        assert_eq!((cam.view_blocked, cam.setting), (true, CLOSE_VIEW_ZOOM));
        let mut cam = blocked();
        let scene = Probe::new(true, true);
        cam.release_blocked_tactical(Some(&scene));
        assert_eq!((cam.view_blocked, cam.setting), (false, -1.0));
        assert_eq!(scene.spheres.borrow()[0].1, WIDE_SCALE * PULL_RADIUS);
    }

    const NO_INPUT: ZoomInput = ZoomInput {
        notches: 0.0,
        sensitivity: 2.0,
        dialogue: false,
    };

    /// `OnZoomChanged` (0x0076FAA0) and `ReleaseBlockedTactical` (0x0076FBC0): a tactical camera whose place the scene found
    /// in the level takes the zoom back to the close side of the band with no input, and stays out of the tactical view
    /// until the wide test passes; the camera never sits in a wall.
    #[test]
    fn a_tactical_camera_in_the_level_gives_the_zoom_back_until_it_clears() {
        let mut cam = tactical_zoom();
        cam.zoom_blocked = true;
        cam.zoom_frame(NO_INPUT, Some(&Solid(false)), 1.0 / 60.0);
        assert!(cam.setting >= CLOSE_VIEW_ZOOM && cam.view_blocked && !cam.zoom_blocked);
        // Blocked still: it stays out.
        cam.release_blocked_tactical(Some(&Solid(true)));
        assert!(cam.setting >= CLOSE_VIEW_ZOOM && cam.view_blocked);
        // Clear: the setting goes all the way out again.
        cam.release_blocked_tactical(Some(&Solid(false)));
        assert_eq!((cam.setting, cam.view_blocked), (-1.0, false));
        // A level of rooms is always clear, whatever the scene says.
        let mut rooms = Camera {
            room_level: true,
            ..tactical_zoom()
        };
        assert!(rooms.tactical_view_clear(Some(&Solid(true)), true));
        rooms.view_blocked = true;
        rooms.release_blocked_tactical(Some(&Solid(true)));
        assert_eq!(rooms.setting, -1.0);
    }

    /// `OnZoomChanged` (0x007EE680) sends the tutorial event 0x429 for a change above zero or a setting at the maximum, and for
    /// no other: a notch out below the maximum sends nothing.
    #[test]
    fn zooming_in_is_due_a_tutorial_event() {
        let notch = |notches: f32, setting: f32| {
            let mut cam = Camera {
                zoom: setting,
                setting,
                ..Camera::default()
            };
            cam.zoom_frame(ZoomInput { notches, ..NO_INPUT }, None, 1.0 / 60.0);
            cam.take_zoom_event()
        };
        assert!(notch(1.0, 0.0), "a change toward the close view");
        // A zero change the scene's flag lets through, with the setting at the maximum.
        let mut at_max = Camera {
            zoom: 1.0,
            setting: 1.0,
            zoom_blocked: true,
            ..Camera::default()
        };
        at_max.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert!(at_max.take_zoom_event(), "a setting at the maximum");
        assert!(!notch(-1.0, 0.0), "a change away from the close view");
        assert!(!notch(0.0, 0.2), "no change");
    }

    /// `OnZoomChanged`: a notch toward the tactical view stops at 0.5 where the tactical camera would be in the level; a notch
    /// back in lets a block go.
    #[test]
    fn zooming_out_stops_where_the_tactical_view_is_blocked() {
        let out = ZoomInput {
            notches: -10.0,
            ..NO_INPUT
        };
        let mut cam = Camera {
            zoom: 0.9,
            setting: 0.9,
            focus: Some(Vec3::ZERO),
            ..Camera::default()
        };
        cam.zoom_frame(out, Some(&Solid(true)), 1.0 / 60.0);
        assert_eq!(cam.setting, CLOSE_VIEW_ZOOM);
        let mut free = Camera {
            zoom: 0.9,
            setting: 0.9,
            focus: Some(Vec3::ZERO),
            ..Camera::default()
        };
        free.zoom_frame(out, Some(&Solid(false)), 1.0 / 60.0);
        assert!(free.setting < CLOSE_VIEW_ZOOM);
        let mut back = Camera {
            view_blocked: true,
            focus: Some(Vec3::ZERO),
            ..Camera::default()
        };
        back.zoom_frame(
            ZoomInput {
                notches: 1.0,
                ..NO_INPUT
            },
            None,
            1.0 / 60.0,
        );
        assert!(!back.view_blocked);
    }

    /// A camera out of the tactical view (eased zoom at the close end), focused, with the setting given.
    fn close_zoom(setting: f32) -> Camera {
        Camera {
            zoom: 1.0,
            setting,
            focus: Some(Vec3::ZERO),
            ..Camera::default()
        }
    }

    fn notches(notches: f32) -> ZoomInput {
        ZoomInput { notches, ..NO_INPUT }
    }

    /// The change one frame of `n` notches makes to the setting at [`NO_INPUT`]'s sensitivity.
    fn change_of(n: f32) -> f32 {
        n * NO_INPUT.sensitivity * ZOOM_STEP
    }

    /// `CameraControllerBase::Update` (0x007EEB70): with no script zoom pending (+0x50 == -9999, 0x007EEC29) the frame's
    /// zoom input moves the setting through `ApplyZoomDelta` (0x007EDBD0, the CALL at 0x007EECA6).
    #[test]
    fn update_0x007eeb70_applies_the_zoom_input_with_none_pending() {
        let mut cam = close_zoom(0.2);
        cam.zoom_frame(notches(1.0), None, 0.1);
        assert_eq!(cam.setting, 0.2 + change_of(1.0));
        let mut out = close_zoom(0.8);
        out.zoom_frame(notches(-1.0), None, 0.1);
        assert_eq!(out.setting, 0.8 + change_of(-1.0));
    }

    /// `CameraControllerBase::Update` (0x007EEB70): while a script zoom is pending the input is dropped and the setting
    /// moves by dt, down when at or over the value asked for (0x007EEC79), up when under it (0x007EEC54).
    #[test]
    fn update_0x007eeb70_moves_a_pending_zoom_by_dt_and_drops_the_input() {
        let dt = 0.1;
        for (pending, want) in [(0.0, 0.2 - dt), (0.2, 0.2 - dt), (0.9, 0.2 + dt)] {
            let mut cam = Camera {
                zoom_pending: Some(pending),
                ..close_zoom(0.2)
            };
            cam.zoom_frame(notches(3.0), None, dt);
            assert_eq!(cam.setting, want, "pending {pending}");
            assert_eq!(cam.zoom_pending, Some(pending), "pending {pending}");
        }
    }

    /// `CameraControllerBase::Update` (0x007EEB70): a pending zoom ends only past an end, the setting put at that end
    /// (+0x68 = 1 at 0x007EEC6E, +0x64 = -1 at 0x007EEC93) and the pending cleared; short of the end it goes on.
    #[test]
    fn update_0x007eeb70_ends_a_pending_zoom_only_past_an_end() {
        let mut up = Camera {
            zoom_pending: Some(1.0),
            ..close_zoom(0.95)
        };
        up.zoom_frame(NO_INPUT, None, 0.1);
        assert_eq!((up.setting, up.zoom_pending), (1.0, None));
        assert_eq!(pending_zoom(-0.95, -1.0, 0.1), (-1.0, None));
        assert_eq!(pending_zoom(-0.85, -1.0, 0.1), (-0.85 - 0.1, Some(-1.0)));
    }

    /// `CameraControllerBase::Update` (0x007EEB70, 0x007EEBFD..0x007EEC04): with the pitch lock (+0x5C) at 1 the tilt
    /// is zeroed before it reaches the rig; the turn still goes.
    #[test]
    fn update_0x007eeb70_drops_the_tilt_while_the_pitch_is_locked() {
        let mut cam = Camera {
            pitch_lock: true,
            ..Camera::default()
        };
        let (yaw, pitch) = (cam.yaw, cam.pitch);
        cam.orbit_frame(1.0, 5.0, 1.0 / 30.0);
        assert_eq!(cam.pitch, pitch);
        assert_eq!(cam.pitch_speed, 0.0);
        assert_ne!(cam.yaw, yaw);
        let mut free = Camera::default();
        free.orbit_frame(0.0, 5.0, 1.0 / 30.0);
        assert_ne!(free.pitch, pitch);
    }

    /// `CameraControllerBase::Update` (0x007EEB70): the rates reach the rig negated (+0x44 = -turn at 0x007EEC17, +0x48 =
    /// -tilt at 0x007EEC20): a positive turn lowers the yaw, a positive tilt lowers the pitch.
    #[test]
    fn update_0x007eeb70_hands_the_rates_on_negated() {
        let mut cam = Camera::default();
        let (yaw, pitch) = (cam.yaw, cam.pitch);
        cam.orbit_frame(1.0, 1.0, 1.0 / 30.0);
        assert!(cam.yaw < yaw, "{} {yaw}", cam.yaw);
        assert!(cam.pitch < pitch, "{} {pitch}", cam.pitch);
    }

    /// `CameraControllerBase::Update` (0x007EEB70, `SetZoom(GetNormalizedZoom)` 0x007EECB3..0x007EECBF): the rig's zoom is
    /// aimed at the setting as this frame's input left it, and eases there.
    #[test]
    fn update_0x007eeb70_aims_the_scene_zoom_at_the_new_setting() {
        let mut cam = close_zoom(0.6);
        cam.zoom_frame(notches(1.0), None, 1.0 / 30.0);
        let goal = 0.6 + change_of(1.0);
        assert!(cam.zoom < 1.0 && cam.zoom > goal, "{}", cam.zoom);
        for _ in 0..300 {
            cam.zoom_frame(NO_INPUT, None, 1.0 / 30.0);
        }
        assert_eq!(cam.setting, goal);
        assert_eq!(cam.zoom, goal);
    }

    /// `CameraControllerBase` (0x007EEA0F): +0x50 is -9999, no script zoom pending, so the first update's zoom is the
    /// player's notch (the base update's pending test, 0x007EEB70).
    #[test]
    fn camera_controller_base_0x007ee9b0_has_no_zoom_pending() {
        let mut cam = Camera::default();
        assert_eq!(cam.zoom_pending, None);
        let was = cam.setting;
        cam.zoom_frame(notches(-1.0), None, 1.0 / 60.0);
        assert_eq!(cam.setting, was + change_of(-1.0));
    }

    /// `CameraControllerBase` (0x007EE9F0): +0x26 starts clear, so a frame of no notches runs no `OnZoomChanged`
    /// (0x007EE680): at the setting's maximum that would have raised the zoom event.
    #[test]
    fn camera_controller_base_0x007ee9b0_starts_with_the_zoom_unblocked() {
        let mut cam = Camera::default();
        assert!(!cam.zoom_blocked);
        assert_eq!(cam.setting, 1.0);
        cam.zoom_frame(notches(0.0), None, 1.0 / 60.0);
        assert!(!cam.take_zoom_event());
        assert_eq!(cam.setting, 1.0);
    }

    /// `CameraControllerBase` (0x007EEA32): the turn ramp (+0x6C) starts at 0.
    #[test]
    fn camera_controller_base_0x007ee9b0_starts_the_turn_ramp_at_0() {
        assert_eq!(Camera::default().turn_ramp, 0.0);
    }

    /// `CameraControllerBase` (0x007EEA2A, 0x007EEA2F): the setting's ends are -1 (+0x64) and 1 (+0x68), which
    /// `OnZoomChanged` (0x007EE680) clamps to: a new camera, its setting at 1, zoomed in a notch stays at 1, and one
    /// zoomed out past -1 by a script's pending zoom stops at -1.
    #[test]
    fn camera_controller_base_0x007ee9b0_sets_the_settings_ends_to_minus_1_and_1() {
        let mut cam = Camera::default();
        cam.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(cam.setting, 1.0);
        assert_eq!(pending_zoom(-0.95, -1.0, 0.1), (-1.0, None));
    }

    /// `CameraControllerBase` (0x007EE9E1): the pivot height (+0x2C) starts at 0, and `UpdateTargetHeight` (0x007EEA70)
    /// eases it up from there: one frame toward a 1.75 m creature goes part of the way, not all of it.
    #[test]
    fn camera_controller_base_0x007ee9b0_eases_the_pivot_height_up_from_0() {
        let mut cam = Camera::default();
        assert_eq!(cam.height, 0.0);
        cam.update_target_height(1.75, 1.0 / 60.0);
        assert!(cam.height > 0.0 && cam.height < 1.75, "{}", cam.height);
    }

    /// A camera whose pivot height is `height`, after one `UpdateTargetHeight` toward `tall` over `dt`.
    fn target_height_after(height: f32, tall: f32, dt: f32) -> f32 {
        let mut cam = Camera {
            height,
            ..Camera::default()
        };
        cam.update_target_height(tall, dt);
        cam.height
    }

    /// 0x007EEB0C, 0x007EEB1A: a height nearer the creature's than the 1e-6 at 0x00B24554 is put on it, from under it
    /// and from over it, where the ease's step alone would leave it short.
    #[test]
    fn update_target_height_0x007eea70_snaps_a_gap_under_the_epsilon_to_the_creatures_height() {
        let under = 1.75 - TARGET_HEIGHT_SNAP / 2.0;
        let over = 1.75 + TARGET_HEIGHT_SNAP / 2.0;
        assert!(under < 1.75 && over > 1.75);
        assert_eq!(target_height_after(under, 1.75, 0.001), 1.75);
        assert_eq!(target_height_after(over, 1.75, 0.001), 1.75);
    }

    /// 0x007EEB04, 0x007EEB28, 0x007EEB5E: a height under the creature's rises by the gap over the ease seconds
    /// (0x00C11C30) times the frame.
    #[test]
    fn update_target_height_0x007eea70_rises_by_the_gap_over_the_ease_seconds_times_the_frame() {
        assert_eq!(TARGET_HEIGHT_EASE_SECONDS, 0.15);
        let dt = 1.0 / 60.0;
        let step = 1.75 / TARGET_HEIGHT_EASE_SECONDS * dt;
        assert_eq!(target_height_after(0.0, 1.75, dt), step);
    }

    /// 0x007EEB42, 0x007EEB4F: a height over the creature's falls by the same step, the step times -1.0.
    #[test]
    fn update_target_height_0x007eea70_falls_by_the_same_step_where_the_height_is_over_the_creatures() {
        let dt = 1.0 / 60.0;
        let step = 1.75 / TARGET_HEIGHT_EASE_SECONDS * dt;
        assert_eq!(target_height_after(2.0, 0.25, dt), 2.0 - step);
    }

    /// 0x007EEB2C: the step is the whole gap at most, so a frame longer than the ease seconds lands the height on the
    /// creature's and not past it, rising or falling.
    #[test]
    fn update_target_height_0x007eea70_steps_the_whole_gap_at_most() {
        assert_eq!(target_height_after(0.0, 1.75, 1.0), 1.75);
        assert_eq!(target_height_after(2.0, 0.25, 1.0), 0.25);
    }

    /// 0x007EEB15: only a gap under the epsilon is snapped. A gap of the epsilon itself is eased, a short frame
    /// leaving the height between where it was and the creature's.
    #[test]
    fn update_target_height_0x007eea70_eases_a_gap_of_the_epsilon_itself() {
        let h = target_height_after(0.0, TARGET_HEIGHT_SNAP, 1.0 / 60.0);
        assert!(h > 0.0 && h < TARGET_HEIGHT_SNAP, "{h}");
    }

    /// `OnZoomChanged` (0x0076FAA0): in the tactical view (+0x90) with the scene's flag (+0x26) up, a setting under the
    /// close view's zoom (0x00C0DFFC) is raised to it and the view is blocked (+0x9E = 1, 0x0076FADF); the base then clears
    /// the flag.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_flagged_tactical_view_raises_the_setting_and_blocks() {
        let mut cam = Camera {
            zoom_blocked: true,
            ..tactical_zoom()
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(cam.setting, CLOSE_VIEW_ZOOM);
        assert!(cam.view_blocked);
        assert!(!cam.zoom_blocked);
    }

    /// A setting already over the close view's zoom is kept as it is (the max at 0x0076FACF), and the view is blocked all
    /// the same.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_flagged_tactical_view_keeps_a_higher_setting() {
        let mut cam = Camera {
            setting: 0.8,
            zoom_blocked: true,
            ..tactical_zoom()
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(cam.setting, 0.8);
        assert!(cam.view_blocked);
    }

    /// In the tactical view with the scene's flag down (`JZ` 0x0076FAB9), neither the clearance test nor the block runs:
    /// a notch out from the far end only clamps, and a notch in leaves a block standing (the clear of +0x9E is the other
    /// branch's).
    #[test]
    fn on_zoom_changed_0x0076faa0_an_unflagged_tactical_view_changes_only_by_the_base() {
        let scene = Spheres::new(true);
        let mut out = tactical_zoom();
        out.zoom_frame(notches(-1.0), Some(&scene), 1.0 / 60.0);
        assert_eq!(out.setting, -1.0);
        assert!(!out.view_blocked);
        let mut back = Camera {
            view_blocked: true,
            ..tactical_zoom()
        };
        back.zoom_frame(notches(1.0), Some(&scene), 1.0 / 60.0);
        assert_eq!(back.setting, -1.0 + change_of(1.0));
        assert!(back.view_blocked);
        assert!(scene.asked.borrow().is_empty());
    }

    /// Out of the tactical view, a change below zero whose tactical place is in the level (`IsTacticalViewClear(false)`
    /// failing, 0x0076FB0D) stops the setting at the close view's zoom.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_notch_out_where_the_tactical_view_is_blocked_stops_at_the_close_view() {
        let mut cam = close_zoom(0.55);
        cam.zoom_frame(notches(-1.0), Some(&Solid(true)), 1.0 / 60.0);
        assert_eq!(cam.setting, CLOSE_VIEW_ZOOM);
        assert!(!cam.view_blocked);
    }

    /// Where the test passes (`JNZ` 0x0076FB33 at 0x0076FB0D) the setting is where the change put it.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_notch_out_where_the_tactical_view_is_clear_goes_through() {
        let mut cam = close_zoom(0.55);
        cam.zoom_frame(notches(-1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert_eq!(cam.setting, 0.55 + change_of(-1.0));
        assert!(cam.setting < CLOSE_VIEW_ZOOM);
    }

    /// A change above zero out of the tactical view clears the block (+0x9E = 0, 0x0076FB44) without asking the scene, and
    /// a setting under the close view's zoom is not raised.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_notch_in_lifts_the_block_without_the_clearance_test() {
        let scene = Spheres::new(true);
        let mut cam = Camera {
            view_blocked: true,
            ..close_zoom(0.2)
        };
        cam.zoom_frame(notches(1.0), Some(&scene), 1.0 / 60.0);
        assert!(!cam.view_blocked);
        assert_eq!(cam.setting, 0.2 + change_of(1.0));
        assert!(scene.asked.borrow().is_empty());
    }

    /// A change of exactly zero (the scene's flag letting it through) is neither below nor above zero (`TEST AH, 0x41` at
    /// 0x0076FAFD and 0x0076FB3F): no clearance test, no raise, and the block stands.
    #[test]
    fn on_zoom_changed_0x0076faa0_a_zero_change_neither_tests_nor_lifts() {
        let scene = Spheres::new(true);
        let mut cam = Camera {
            view_blocked: true,
            zoom_blocked: true,
            ..close_zoom(0.2)
        };
        cam.zoom_frame(NO_INPUT, Some(&scene), 1.0 / 60.0);
        assert_eq!(cam.setting, 0.2);
        assert!(cam.view_blocked);
        assert!(!cam.zoom_blocked);
        assert!(scene.asked.borrow().is_empty());
    }

    /// Every way through ends in the base's `OnZoomChanged` (0x007EE680, called at 0x0076FAED and 0x0076FB51): the setting
    /// clamped to [-1, 1] and the scene's flag cleared.
    #[test]
    fn on_zoom_changed_0x0076faa0_every_path_ends_in_the_base_clamp() {
        let mut flagged = Camera {
            setting: 0.95,
            zoom_blocked: true,
            ..tactical_zoom()
        };
        flagged.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(flagged.setting, 1.0);
        assert!(!flagged.zoom_blocked);
        let mut tactical = tactical_zoom();
        tactical.zoom_frame(notches(-1.0), None, 1.0 / 60.0);
        assert_eq!(tactical.setting, -1.0);
        let mut close = Camera {
            zoom_blocked: true,
            ..close_zoom(0.95)
        };
        close.zoom_frame(notches(1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert_eq!(close.setting, 1.0);
        assert!(!close.zoom_blocked);
        let mut far = close_zoom(-0.95);
        far.zoom_frame(notches(-1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert_eq!(far.setting, -1.0);
    }

    /// `GetZoomRange` (0x007EE750): |-1| + |1| = 2, the span `NormalizeZoom` (0x007EE770) divides the setting's distance
    /// from the tactical end by. The tactical end is 0, the close end 1 and the middle a half; the scene's eased zoom
    /// does not count.
    #[test]
    fn get_zoom_range_0x007ee750_normalizes_the_setting_over_a_span_of_two() {
        let at = |setting: f32| {
            Camera {
                zoom: 0.3,
                setting,
                ..Camera::default()
            }
            .get_normalized_zoom()
        };
        assert_eq!(at(-1.0), 0.0);
        assert_eq!(at(1.0), 1.0);
        assert_eq!(at(0.0), 0.5);
        assert_eq!(at(0.5), 0.75);
    }

    /// `NormalizeZoom` (0x007EE770) normalizes what `GetNormalizedZoom` (0x007EE7D0) hands it, the setting (+0x48): the
    /// same setting gives the same value wherever the scene's eased zoom has got to.
    #[test]
    fn normalize_zoom_0x007ee770_ignores_the_eased_zoom() {
        let at = |zoom: f32| {
            Camera {
                zoom,
                setting: -0.5,
                ..Camera::default()
            }
            .get_normalized_zoom()
        };
        assert_eq!(at(-1.0), 0.25);
        assert_eq!(at(0.0), 0.25);
        assert_eq!(at(1.0), 0.25);
    }

    /// `Zoom` (0x007EE7E0): the eased zoom is the scene's s mapped onto -1..1, (1 - s) x -1 + 1 x s, so the scene's s is
    /// its inverse: the tactical end -1 is s = 0, the close end 1 is s = 1, the middle 0 a half; the setting does not count.
    #[test]
    fn zoom_0x007ee7e0_maps_the_scene_zoom_onto_minus_one_to_one() {
        let s = |zoom: f32| {
            Camera {
                zoom,
                setting: 1.0,
                ..Camera::default()
            }
            .scene()
        };
        assert_eq!(s(-1.0), 0.0);
        assert_eq!(s(1.0), 1.0);
        assert_eq!(s(0.0), 0.5);
        assert_eq!(s(0.5), 0.75);
    }

    /// `CameraControllerBase::OnZoomChanged` (0x007EE680, 0x007EE684..0x007EE6D3): the setting is clamped to its ends
    /// (+0x64 = -1, +0x68 = 1, set by the constructor 0x007EE9B0); one inside them is kept as it is.
    #[test]
    fn on_zoom_changed_0x007ee680_clamps_the_setting_to_its_ends() {
        let mut over = close_zoom(0.95);
        over.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(over.setting, 1.0);
        let mut under = close_zoom(-0.95);
        under.zoom_frame(notches(-1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert_eq!(under.setting, -1.0);
        let mut inside = close_zoom(0.2);
        inside.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(inside.setting, 0.2 + change_of(1.0));
    }

    /// The event 0x429 is due when the clamped setting equals the maximum (the FUCOMP at 0x007EE6DE), whatever the change:
    /// a change of zero at the maximum sends it, and so does a setting pushed past 1 and clamped back.
    #[test]
    fn on_zoom_changed_0x007ee680_a_setting_at_the_maximum_is_due_the_event() {
        let mut still = Camera {
            zoom_blocked: true,
            ..close_zoom(1.0)
        };
        still.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(still.setting, 1.0);
        assert!(still.take_zoom_event());
        assert!(!still.take_zoom_event(), "taken once");
        let mut past = close_zoom(0.95);
        past.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(past.setting, 1.0);
        assert!(past.take_zoom_event());
    }

    /// Below the maximum the event is due only for a change above zero (the FCOMP at 0x007EE6E9): a change of zero or
    /// below sends nothing.
    #[test]
    fn on_zoom_changed_0x007ee680_below_the_maximum_only_a_change_in_is_due_the_event() {
        let mut zero = Camera {
            zoom_blocked: true,
            ..close_zoom(0.2)
        };
        zero.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert!(!zero.take_zoom_event());
        let mut out = close_zoom(0.2);
        out.zoom_frame(notches(-1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert!(!out.take_zoom_event());
        let mut toward = close_zoom(0.2);
        toward.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert!(toward.setting < 1.0);
        assert!(toward.take_zoom_event());
    }

    /// Every call clears the scene's flag (+0x26, 0x007EE738), with the event sent or not.
    #[test]
    fn on_zoom_changed_0x007ee680_always_clears_the_scenes_flag() {
        let mut sent = Camera {
            zoom_blocked: true,
            ..close_zoom(0.2)
        };
        sent.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert!(sent.take_zoom_event());
        assert!(!sent.zoom_blocked);
        let mut unsent = Camera {
            zoom_blocked: true,
            ..close_zoom(0.2)
        };
        unsent.zoom_frame(notches(-1.0), Some(&Solid(false)), 1.0 / 60.0);
        assert!(!unsent.take_zoom_event());
        assert!(!unsent.zoom_blocked);
    }

    /// `ApplyZoomDelta` (0x007EDBD0): a delta of zero with the scene's flag (+0x26) down returns at 0x007EDC08 before
    /// `OnZoomChanged`, so a setting at the maximum sends no tutorial event and a block stands.
    #[test]
    fn apply_zoom_delta_0x007edbd0_a_zero_delta_with_the_flag_down_does_nothing() {
        let mut cam = Camera {
            view_blocked: true,
            ..close_zoom(1.0)
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(cam.setting, 1.0);
        assert!(!cam.take_zoom_event());
        assert!(cam.view_blocked);
        assert!(!cam.zoom_blocked);
    }

    /// A nonzero delta moves the setting (+0x48) by delta x step (+0x4C, MouseZoomSensitivity x 0.05: the FMUL at
    /// 0x007EDBE7 and the FADD at 0x007EDBFA), and `OnZoomChanged` then clamps it to [-1, 1].
    #[test]
    fn apply_zoom_delta_0x007edbd0_a_delta_moves_the_setting_by_the_step() {
        let mut cam = close_zoom(0.2);
        cam.zoom_frame(
            ZoomInput {
                notches: 1.0,
                sensitivity: 3.0,
                ..NO_INPUT
            },
            None,
            1.0 / 60.0,
        );
        assert_eq!(cam.setting, 0.2 + 1.0 * 3.0 * ZOOM_STEP);
        let mut two = close_zoom(0.2);
        two.zoom_frame(notches(2.0), None, 1.0 / 60.0);
        assert_eq!(two.setting, 0.2 + change_of(2.0));
        let mut past = close_zoom(0.95);
        past.zoom_frame(notches(1.0), None, 1.0 / 60.0);
        assert_eq!(past.setting, 1.0);
    }

    /// A delta of zero with the scene's flag up still runs (the CMP at 0x007EDBE1 falls through): the setting moves by
    /// nothing, and `OnZoomChanged` runs with a change of 0. It clears the flag and, at the maximum, sends the event.
    #[test]
    fn apply_zoom_delta_0x007edbd0_a_zero_delta_with_the_flag_up_still_calls_on_zoom_changed() {
        let mut cam = Camera {
            zoom_blocked: true,
            ..close_zoom(1.0)
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(cam.setting, 1.0);
        assert!(!cam.zoom_blocked);
        assert!(cam.take_zoom_event());
    }

    /// `OnZoomChanged` gets the scaled change (the FSTP [ESP] at 0x007EDC00), not the raw delta: notches at a
    /// sensitivity of zero are a change of zero, which neither sends the event nor lifts a block, while a notch out at a
    /// real sensitivity asks the scene whether the tactical view is clear.
    #[test]
    fn apply_zoom_delta_0x007edbd0_on_zoom_changed_gets_the_scaled_change() {
        let scene = Spheres::new(true);
        let mut cam = Camera {
            view_blocked: true,
            ..close_zoom(0.2)
        };
        cam.zoom_frame(
            ZoomInput {
                notches: 1.0,
                sensitivity: 0.0,
                ..NO_INPUT
            },
            Some(&scene),
            1.0 / 60.0,
        );
        assert_eq!(cam.setting, 0.2);
        assert!(!cam.take_zoom_event());
        assert!(cam.view_blocked);
        assert!(scene.asked.borrow().is_empty());
        let out_scene = Spheres::new(true);
        let mut out = close_zoom(0.2);
        out.zoom_frame(notches(-1.0), Some(&out_scene), 1.0 / 60.0);
        assert!(!out_scene.asked.borrow().is_empty());
        assert!(!out.take_zoom_event());
    }

    /// The tactical scene mode (`UpdateTacticalCollision` 0x006C3180) flags the controller only when the camera's place is in
    /// the level and the level is not of rooms.
    #[test]
    fn the_tactical_cameras_place_in_the_level_flags_the_zoom() {
        let place = |room_level: bool, scene: &Solid| {
            let mut cam = Camera {
                room_level,
                ..tactical_zoom()
            };
            cam.update_collision_mode();
            cam.pull_in(
                Some(scene),
                Vec3::new(0.0, 0.0, 20.0),
                Vec3::new(0.0, 0.0, 0.0),
                1.0 / 60.0,
            );
            cam.zoom_blocked
        };
        assert!(place(false, &Solid(true)));
        assert!(!place(false, &Solid(false)));
        assert!(!place(true, &Solid(true)));
    }

    /// `CameraRig::UpdateTacticalCollision` (0x006C3180, the RET at 0x006C319D): a clear place, or no world to ask, changes
    /// nothing: a flag down stays down and a flag up stays up.
    #[test]
    fn update_tactical_collision_0x006c3180_a_clear_place_changes_nothing() {
        for blocked in [false, true] {
            for scene in [Some(Solid(false)), None] {
                let mut cam = Camera {
                    zoom_blocked: blocked,
                    ..tactical_zoom()
                };
                cam.pull_in(
                    scene.as_ref().map(|s| s as &dyn Sweeps),
                    Vec3::new(1.0, 2.0, 20.0),
                    Vec3::ZERO,
                    1.0 / 60.0,
                );
                assert_eq!(cam.zoom_blocked, blocked);
            }
        }
    }

    /// `CameraRig::FlagControllerBlocked` (0x006C2930, the store at 0x006C2942): the controller's flag (+0x26) is only ever
    /// raised: a place in the level raises it, and a clear place leaves a flag already up as it is.
    #[test]
    fn flag_controller_blocked_0x006c2930_only_raises_the_flag() {
        let frame = |blocked: bool, scene: &Solid| {
            let mut cam = Camera {
                zoom_blocked: blocked,
                ..tactical_zoom()
            };
            cam.pull_in(Some(scene), Vec3::new(1.0, 2.0, 20.0), Vec3::ZERO, 1.0 / 60.0);
            cam.zoom_blocked
        };
        assert!(frame(false, &Solid(true)), "a place in the level raises it");
        assert!(frame(true, &Solid(true)), "raised again, it stays up");
        assert!(frame(true, &Solid(false)), "a clear place does not lower it");
    }

    /// `World::OverlapSphereNearest` (0x006493E0) takes the centre, radius and mask as its caller gives them (0x00649442-
    /// 0x00649450): `UpdateTacticalCollision` (0x006C3180, through `IsSphereClear` 0x006C28B0) asks a 0.25 m sphere at the
    /// orbit's place under 0x1024, once.
    #[test]
    fn overlap_sphere_nearest_is_asked_at_the_orbits_place() {
        struct Spheres(std::cell::RefCell<Vec<(Vec3, f32, u32)>>);
        impl Sweeps for Spheres {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                None
            }
            fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
                true
            }
            fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
                self.0.borrow_mut().push((at, radius, mask));
                false
            }
        }
        let scene = Spheres(std::cell::RefCell::new(Vec::new()));
        let mut cam = tactical_zoom();
        let raw = Vec3::new(1.0, 2.0, 20.0);
        cam.pull_in(Some(&scene), raw, Vec3::ZERO, 1.0 / 60.0);
        assert_eq!(*scene.0.borrow(), vec![(raw, PULL_RADIUS, PULL_MASK)]);
        assert!(cam.zoom_blocked);
    }

    /// `SetPitchLockForView` (0x0076EA90) and `UpdatePitch` (0x0076F1B0): the mouse's pitch is locked in the tactical view and
    /// free in the close view and while the band's pitch is the kept one's.
    #[test]
    fn the_mouses_pitch_is_locked_only_in_the_tactical_view() {
        let lock = |zoom: f32, kept: Option<f32>, flag: bool| {
            let mut cam = Camera {
                zoom,
                setting: zoom,
                tactical_view: flag,
                pitch_kept: kept,
                ..Camera::default()
            };
            cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
            cam.pitch_lock
        };
        assert!(!lock(0.9, None, false));
        assert!(lock(-1.0, None, true));
        assert!(!lock(-0.5, Some(1.0), true));
    }

    /// `GetViewBlend(true)` (0x0076EAB0): 0 at and above `CLOSE_VIEW_ZOOM` (0x0076EB3B), and below it
    /// 1 - |z + 1| / |-1 - 0.5| (0x0076EB40-0x0076EB86): linear from 0 at 0.5 to 1 at the tactical view.
    #[test]
    fn get_view_blend_0x0076eab0_rises_from_the_close_view_to_the_tactical_one() {
        let blend = |zoom: f32| {
            Camera {
                zoom,
                setting: zoom,
                ..Camera::default()
            }
            .toward_tactical()
        };
        for z in [1.0, 0.8, CLOSE_VIEW_ZOOM] {
            assert_eq!(blend(z), 0.0, "z {z}");
        }
        for (z, want) in [(-1.0, 1.0), (-0.25, 0.5), (0.2, 0.2), (0.4999, 0.0)] {
            assert!((blend(z) - want).abs() < 1e-3, "z {z}: {}", blend(z));
        }
    }

    /// `GetViewBlend` (0x0076EAB0) reads the eased zoom (`Zoom` 0x007EE7E0 at 0x0076EABC), not the setting (+0x48): the
    /// setting at the tactical view leaves the blend at 0 while the eased zoom is still close.
    #[test]
    fn get_view_blend_0x0076eab0_reads_the_eased_zoom_not_the_setting() {
        let waiting = Camera {
            zoom: 0.9,
            setting: -1.0,
            ..Camera::default()
        };
        assert_eq!(waiting.toward_tactical(), 0.0);
        let following = Camera {
            zoom: -1.0,
            setting: 0.9,
            ..Camera::default()
        };
        assert!((following.toward_tactical() - 1.0).abs() < 1e-6);
    }

    /// `GetViewBlend(true)` (0x0076EAB0) is the one blend its callers share: `GetPivotOffset` (0x0076F6B0) moves the pivot's
    /// height toward `TACTICAL_HEIGHT` by it, and `UpdatePitch` (0x0076F22C) the kept pitch toward `TACTICAL_PITCH`.
    #[test]
    fn get_view_blend_0x0076eab0_is_the_pivots_and_the_kept_pitchs_blend() {
        let mut cam = Camera {
            zoom: -0.25,
            setting: -0.25,
            height: 1.0,
            height_ramp: None,
            pitch_kept: Some(60.0),
            ..Camera::default()
        };
        let t = cam.toward_tactical();
        assert!((t - 0.5).abs() < 1e-6);
        assert!((cam.get_pivot_offset() - (1.0 + (TACTICAL_HEIGHT - 1.0) * t)).abs() < 1e-5);
        cam.update_pitch(-0.25, 0.0);
        let want = (1.0 - t) * 60.0 + TACTICAL_PITCH * t;
        assert!(
            (cam.pitch.to_degrees() - want).abs() < 1e-3,
            "{}",
            cam.pitch.to_degrees()
        );
    }

    /// `SetPitchLockForView` (0x0076EA90): each switch (0x0076FCB5) writes the lock from the flag just set through the
    /// table 0x00B1D928 = {0, 1}, whatever the lock was: the tactical view locks the mouse's pitch and the close view frees
    /// it, on the very frame the eased zoom crosses `CLOSE_VIEW_ZOOM` either way.
    #[test]
    fn set_pitch_lock_for_view_0x0076ea90_locks_the_tactical_view_and_frees_the_close_one() {
        let frame = |zoom: f32, setting: f32, flag: bool, was_locked: bool| {
            let mut cam = Camera {
                zoom,
                setting,
                tactical_view: flag,
                pitch_lock: was_locked,
                pitch_kept: None,
                ..Camera::default()
            };
            cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
            (cam.tactical_view, cam.pitch_lock)
        };
        // Held in either view: the lock is rewritten from the flag, not kept.
        assert_eq!(frame(0.9, 0.9, false, true), (false, false));
        assert_eq!(frame(-1.0, -1.0, true, false), (true, true));
        // The frame the eased zoom crosses under 0.5 locks; the one it reaches 0.5 again frees.
        assert_eq!(frame(CLOSE_VIEW_ZOOM - 0.01, 0.8, false, false), (true, true));
        assert_eq!(frame(CLOSE_VIEW_ZOOM, 0.8, true, true), (false, false));
    }

    /// `UpdateViewSwitch` (0x0076FBF0) sets the lock (0x0076FCB5) before `UpdatePitch` (0x0076FCC2): in the band with a kept
    /// close pitch `UpdatePitch`'s clear (0x0076F225) wins that frame, and once the kept pitch is gone at the far end the
    /// next frame's switch locks the pitch again.
    #[test]
    fn set_pitch_lock_for_view_0x0076ea90_runs_before_update_pitch_clears_it() {
        let mut cam = Camera {
            zoom: -0.5,
            setting: -0.5,
            tactical_view: true,
            pitch_lock: true,
            pitch_kept: Some(60.0),
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert!(cam.tactical_view);
        assert!(!cam.pitch_lock);
        cam.zoom = -1.0;
        cam.setting = -1.0;
        cam.zoom_speed = 0.0;
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        assert_eq!(cam.pitch_kept, None);
        assert!(cam.pitch_lock);
    }

    /// `UpdateViewSwitch` (0x0076FBF0): as the view goes out the controller keeps the rig's pitch (+0x98) in degrees, the
    /// rig's radians times the double at 0x00AF0E50 (0x0076FC44).
    #[test]
    fn update_view_switch_0x0076fbf0_keeps_the_rigs_pitch_in_degrees() {
        /// Fixture: the rig's pitch as the view goes out, degrees.
        const RIG_PITCH: f32 = 60.0;
        let mut cam = Camera {
            zoom: 0.4,
            setting: 0.4,
            tactical_view: false,
            pitch: degrees_to_radians(RIG_PITCH),
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 1.0 / 60.0);
        let kept = cam.pitch_kept.expect("the pitch is kept as the view goes out");
        assert!((kept - RIG_PITCH).abs() < 1e-3, "{kept}");
    }

    /// Fixture: a camera whose focus ease (`VectorEase` at the controller's +0x130) runs from `from` over 1 s, not begun.
    fn easing_from(from: Vec3) -> Camera {
        Camera {
            easing: Some((from, 0.0, 1.0)),
            eased_at: Some(from),
            ..Camera::default()
        }
    }

    /// `VectorEase::Update` (0x0076F817..0x0076F844): half the length in, the place is the sine curve's midpoint, halfway
    /// from where the ease began to the creature.
    #[test]
    fn vector_ease_update_0x0076f7f0_half_the_length_is_halfway() {
        let mut cam = easing_from(Vec3::ZERO);
        let at = cam.step_ease(Vec3::new(4.0, 2.0, 0.0), 0.5).expect("the ease runs");
        assert!((at - Vec3::new(2.0, 1.0, 0.0)).length() < 1e-5, "{at:?}");
    }

    /// `SineEaseVector` (0x0076EE60): the way is (1 + sin(pi s - pi/2)) / 2, so a quarter through is under 15%.
    #[test]
    fn vector_ease_update_0x0076f7f0_follows_the_sine_curve() {
        let mut cam = easing_from(Vec3::ZERO);
        let at = cam.step_ease(Vec3::new(10.0, 0.0, 0.0), 0.25).expect("the ease runs");
        let want = 10.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        assert!((at.x - want).abs() < 1e-4, "{at:?}");
        assert!(at.x < 1.5);
    }

    /// `StepFocusEase` (0x0076FB83) writes the ease's `to` (+0x140) from the creature before each step: a creature that
    /// moves is what the ease heads for.
    #[test]
    fn vector_ease_update_0x0076f7f0_heads_for_the_creature_where_it_is_now() {
        let mut cam = easing_from(Vec3::ZERO);
        cam.step_ease(Vec3::new(4.0, 0.0, 0.0), 0.25);
        let at = cam.step_ease(Vec3::new(0.0, 8.0, 0.0), 0.25).expect("the ease runs");
        assert!((at - Vec3::new(0.0, 4.0, 0.0)).length() < 1e-5, "{at:?}");
    }

    /// `VectorEase::Update` writes only the place, the elapsed, the share and the running byte (+0x30, +0x50..+0x58):
    /// where the ease began stays.
    #[test]
    fn vector_ease_update_0x0076f7f0_keeps_where_the_ease_began() {
        let from = Vec3::new(1.0, 2.0, 3.0);
        let mut cam = easing_from(from);
        cam.step_ease(Vec3::new(9.0, 9.0, 9.0), 0.3);
        cam.step_ease(Vec3::new(5.0, 5.0, 5.0), 0.3);
        assert_eq!(cam.easing.map(|e| e.0), Some(from));
    }

    /// `VectorEase::Update` (0x0076F84B..0x0076F85B): at or past the length the share is 1, the place is the creature's
    /// and the running byte is cleared.
    #[test]
    fn vector_ease_update_0x0076f7f0_lands_on_the_creature_and_stops() {
        let live = Vec3::new(4.0, 2.0, 1.0);
        for dt in [1.0, 3.0] {
            let mut cam = easing_from(Vec3::ZERO);
            cam.step_ease(live, dt);
            assert_eq!(cam.easing, None, "dt {dt}");
            assert_eq!(cam.eased_at, Some(live), "dt {dt}");
        }
    }

    /// `UpdateFocus` (0x007712C7) reads the running byte after the step: short of the end the focus is the eased place.
    #[test]
    fn vector_ease_update_0x0076f7f0_short_of_the_end_gives_the_eased_place() {
        let mut cam = easing_from(Vec3::ZERO);
        let at = cam.step_ease(Vec3::new(4.0, 0.0, 0.0), 0.9);
        assert!(cam.easing.is_some());
        assert_eq!(at, cam.eased_at);
        assert!(at.is_some());
    }

    /// `UpdateFocus` (0x007712C7..0x007712CF): on the step that ends the ease the byte is already clear, so that frame's
    /// focus is not the eased place.
    #[test]
    fn vector_ease_update_0x0076f7f0_the_ending_step_gives_no_eased_focus() {
        let mut cam = easing_from(Vec3::ZERO);
        assert_eq!(cam.step_ease(Vec3::new(4.0, 0.0, 0.0), 1.0), None);
    }

    /// `VectorEase::Update`'s guard (0x0076F808..0x0076F815): an ease not running is not stepped and gives no place.
    #[test]
    fn vector_ease_update_0x0076f7f0_no_ease_is_not_stepped() {
        let mut cam = Camera::default();
        assert_eq!(cam.step_ease(Vec3::new(4.0, 0.0, 0.0), 0.5), None);
        assert_eq!(cam.easing, None);
    }

    /// `VectorEase::Update` (0x0076F81A..0x0076F825): the elapsed accumulates, so two half steps end the ease as one whole
    /// one does.
    #[test]
    fn vector_ease_update_0x0076f7f0_steps_accumulate() {
        let live = Vec3::new(4.0, 2.0, 0.0);
        let mut cam = easing_from(Vec3::ZERO);
        assert!(cam.step_ease(live, 0.5).is_some());
        assert_eq!(cam.step_ease(live, 0.5), None);
        assert_eq!(cam.easing, None);
        assert_eq!(cam.eased_at, Some(live));
    }

    /// Fixture: a camera at the eased zoom `zoom` with the setting `setting`, its own height 1, and, when `ramp` is given,
    /// a running height ramp whose last value is that.
    fn pivot_camera(zoom: f32, setting: f32, ramp: Option<f32>) -> Camera {
        Camera {
            zoom,
            setting,
            height: 1.0,
            height_ramp: ramp.map(|_| (0.5, 0.2, 1.0)),
            ramped: ramp.unwrap_or(7.0),
            ..Camera::default()
        }
    }

    /// `GetPivotOffset` (0x0076F657..0x0076F671): while the height ramp runs (+0x1AC) the height is the ramp's last value
    /// (+0x19C), not the camera's.
    #[test]
    fn get_pivot_offset_0x0076f640_takes_the_running_ramps_value() {
        assert_eq!(pivot_camera(1.0, 1.0, Some(3.0)).get_pivot_offset(), 3.0);
    }

    /// `GetPivotOffset` over the base's (0x007EDC40, 0x007EDC4B): with no ramp running the height is the camera's own
    /// (+0x2C), whatever the ramp last held.
    #[test]
    fn get_pivot_offset_0x0076f640_without_a_ramp_is_the_cameras_height() {
        assert_eq!(pivot_camera(1.0, 1.0, None).get_pivot_offset(), 1.0);
        let tall = Camera {
            height: 2.5,
            ..pivot_camera(1.0, 1.0, None)
        };
        assert_eq!(tall.get_pivot_offset(), 2.5);
    }

    /// `GetPivotOffset` (0x0076F69D..0x0076F6AA): at or above `CLOSE_VIEW_ZOOM` of the eased zoom the height is not
    /// blended at all.
    #[test]
    fn get_pivot_offset_0x0076f640_is_unblended_at_and_above_the_close_view() {
        for zoom in [CLOSE_VIEW_ZOOM, 0.8, 1.0] {
            assert_eq!(pivot_camera(zoom, zoom, None).get_pivot_offset(), 1.0, "zoom {zoom}");
            assert_eq!(
                pivot_camera(zoom, zoom, Some(3.0)).get_pivot_offset(),
                3.0,
                "zoom {zoom}"
            );
        }
    }

    /// `GetPivotOffset` (0x0076F6A7): a NaN eased zoom compares unordered and skips the blend.
    #[test]
    fn get_pivot_offset_0x0076f640_skips_the_blend_for_a_nan_zoom() {
        assert_eq!(pivot_camera(f32::NAN, 0.0, None).get_pivot_offset(), 1.0);
    }

    /// `GetPivotOffset` (0x0076F6AC..0x0076F6D0): under `CLOSE_VIEW_ZOOM` the height is (1 - t) x height +
    /// `TACTICAL_HEIGHT` x t, t = `GetViewBlend(true)`: exactly `TACTICAL_HEIGHT` at the tactical end, the mean halfway.
    #[test]
    fn get_pivot_offset_0x0076f640_blends_toward_the_tactical_height_in_the_band() {
        assert_eq!(pivot_camera(-1.0, -1.0, None).get_pivot_offset(), TACTICAL_HEIGHT);
        let mid = pivot_camera(-0.25, -0.25, None).get_pivot_offset();
        assert!((mid - (1.0 + TACTICAL_HEIGHT) / 2.0).abs() < 1e-6, "{mid}");
        let near = pivot_camera(0.2, 0.2, None).get_pivot_offset();
        assert!((near - (0.8 + TACTICAL_HEIGHT * 0.2)).abs() < 1e-6, "{near}");
    }

    /// `GetPivotOffset` (0x0076F690, `Zoom` 0x007EE7E0): the blend is the eased zoom's, not the setting's.
    #[test]
    fn get_pivot_offset_0x0076f640_reads_the_eased_zoom_not_the_setting() {
        assert_eq!(pivot_camera(0.9, -1.0, None).get_pivot_offset(), 1.0);
        assert_eq!(pivot_camera(-1.0, 0.9, None).get_pivot_offset(), TACTICAL_HEIGHT);
    }

    /// `GetPivotOffset` (0x0076F68D, then 0x0076F6C3 reading out +8): a running ramp's value is what is blended.
    #[test]
    fn get_pivot_offset_0x0076f640_blends_the_ramps_value() {
        assert_eq!(pivot_camera(-1.0, -1.0, Some(3.0)).get_pivot_offset(), TACTICAL_HEIGHT);
        let mid = pivot_camera(-0.25, -0.25, Some(3.0)).get_pivot_offset();
        assert!((mid - (3.0 + TACTICAL_HEIGHT) / 2.0).abs() < 1e-6, "{mid}");
    }

    /// Fixture: the rig's pitch and far pitch after a reset behind a new creature (`ResetBehind` 0x00770FF0 calling
    /// `SetPitchFromZoom` 0x0076F550), from a camera with the given eased zoom, setting and close pitch.
    fn set_pitch_from_zoom_of(zoom: f32, setting: f32, close: f32) -> Camera {
        let mut cam = Camera {
            zoom,
            setting,
            close_pitch: close,
            pitch: 2.5,
            far_pitch: 2.0,
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &[]);
        cam
    }

    /// `SetPitchFromZoom` (0x0076F550, `GetNormalizedZoom` 0x007EE7D0 on +0x48): the weight is the setting's, not the
    /// eased zoom's: the same setting gives the same pitch wherever the eased zoom has got to.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_weighs_by_the_setting_not_the_eased_zoom() {
        let a = set_pitch_from_zoom_of(1.0, -1.0, RESET_PITCH);
        let b = set_pitch_from_zoom_of(-1.0, -1.0, RESET_PITCH);
        assert_eq!(a.pitch, b.pitch);
        assert_eq!(a.pitch, degrees_to_radians(TACTICAL_PITCH));
        let c = set_pitch_from_zoom_of(-1.0, 1.0, RESET_PITCH);
        assert_eq!(c.pitch, degrees_to_radians(RESET_PITCH));
    }

    /// `SetPitchFromZoom` (0x0076F567..0x0076F56B): at the tactical end of the setting the pitch is
    /// `s_tacticalPitchDegrees`, whatever the close pitch.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_tactical_setting_is_the_tactical_pitch() {
        for close in [30.0, RESET_PITCH, 120.0] {
            let cam = set_pitch_from_zoom_of(0.0, -1.0, close);
            assert_eq!(cam.pitch, degrees_to_radians(TACTICAL_PITCH), "close {close}");
        }
    }

    /// `SetPitchFromZoom` (0x0076F571..0x0076F577): at the close end of the setting the pitch is the controller's close
    /// pitch (+0x94), whatever it is.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_close_setting_is_the_close_pitch() {
        for close in [30.0, 60.0, RESET_PITCH, 120.0] {
            let cam = set_pitch_from_zoom_of(0.0, 1.0, close);
            assert_eq!(cam.pitch, degrees_to_radians(close), "close {close}");
        }
    }

    /// `SetPitchFromZoom` (0x0076F562..0x0076F579): between the ends the degrees are a straight blend,
    /// (1 - s) x 45 + close x s: a setting of 0 (s = 0.5) and a close pitch of 85 give 65 degrees, -0.5 (s = 0.25) 55.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_blends_straight_between_the_ends() {
        let mid = set_pitch_from_zoom_of(0.0, 0.0, 85.0);
        assert_eq!(mid.pitch, degrees_to_radians(65.0));
        let quarter = set_pitch_from_zoom_of(0.0, -0.5, 85.0);
        assert_eq!(quarter.pitch, degrees_to_radians(55.0));
    }

    /// `SetPitchFromZoom` (0x0076F583..0x0076F589): the degrees are turned by the double at 0x00AF14C0
    /// (`RADIANS_PER_DEGREE`, not pi / 180) and rounded to a float.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_turns_degrees_by_the_exe_double() {
        let cam = set_pitch_from_zoom_of(0.0, 0.0, 85.0);
        let want = (65.0_f64 * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        assert_eq!(cam.pitch, want);
    }

    /// `SetPitchFromZoom` to `CameraRig::SetPitch` (0x006C2BD7..0x006C2BDA): the rig's pitch (+0x20) and far pitch
    /// (+0x50) both become the value, whatever either held.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_sets_both_the_pitch_and_the_far_pitch() {
        let cam = set_pitch_from_zoom_of(0.3, 0.5, 70.0);
        let want = degrees_to_radians(0.25 * TACTICAL_PITCH + 0.75 * 70.0);
        assert_eq!(cam.pitch, want);
        assert_eq!(cam.far_pitch, want);
    }

    /// `SetPitchFromZoom` (0x0076F554..0x0076F571): the setting (+0x48) and the close pitch (+0x94) are only read.
    #[test]
    fn set_pitch_from_zoom_0x0076f550_leaves_the_setting_and_close_pitch() {
        let cam = set_pitch_from_zoom_of(0.3, 0.5, 70.0);
        assert_eq!(cam.setting, 0.5);
        assert_eq!(cam.close_pitch, 70.0);
        assert_eq!(cam.zoom, 0.3);
    }

    /// `CameraControllerExplore` (0x0076F9F3..0x0076F9F5): a new camera's zoom setting is the close end, 1.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_the_setting_at_the_close_end() {
        assert_eq!(Camera::default().setting, 1.0);
    }

    /// `CameraControllerExplore` (0x0076F9F8..0x0076F9FE): the close pitch starts at `s_closeViewPitchDegrees`.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_the_close_pitch_at_85() {
        assert_eq!(Camera::default().close_pitch, RESET_PITCH);
    }

    /// `CameraControllerExplore` (0x0076FA0A..0x0076FA16): +0x98 is 65505, no kept pitch.
    #[test]
    fn camera_controller_explore_0x0076f890_keeps_no_pitch() {
        assert_eq!(Camera::default().pitch_kept, None);
    }

    /// `CameraControllerExplore` (0x0076F9ED): the view flag starts clear, the close view.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_in_the_close_view() {
        let cam = Camera::default();
        assert!(!cam.tactical_view);
        assert!(!cam.is_tactical_view());
    }

    /// `CameraControllerExplore` (0x0076FA10, 0x0076FA1C): not a level of rooms, the tactical view not blocked.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_neither_rooms_nor_blocked() {
        let cam = Camera::default();
        assert!(!cam.room_level);
        assert!(!cam.view_blocked);
    }

    /// `CameraControllerExplore` (0x0076F90D..0x0076F92D, 0x0076FA28..0x0076FA46): no pan, no drag, the grab's pixel the
    /// no-drag point.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_with_no_pan_or_grab() {
        let cam = Camera::default();
        assert_eq!(cam.pan, Vec2::ZERO);
        assert!(cam.grab.is_none());
    }

    /// `CameraControllerExplore` (0x0076FA40): the pull toward the party has no speed.
    #[test]
    fn camera_controller_explore_0x0076f890_starts_with_no_party_pull() {
        assert_eq!(Camera::default().pull_party, 0.0);
    }

    /// `CameraControllerExplore` (0x0076F9A5, 0x0076F9B1): no focus ease runs, so a step gives no eased focus.
    #[test]
    fn camera_controller_explore_0x0076f890_runs_no_focus_ease() {
        let mut cam = Camera::default();
        assert!(cam.easing.is_none());
        assert_eq!(cam.step_ease(Vec3::new(3.0, 0.0, 0.0), 0.1), None);
    }

    /// `CameraControllerExplore` (0x0076F9DB): no height ramp runs, so the pivot's height is the camera's.
    #[test]
    fn camera_controller_explore_0x0076f890_runs_no_height_ramp() {
        let mut cam = Camera::default();
        assert!(cam.height_ramp.is_none());
        let height = cam.height;
        assert_eq!(cam.step_height_ramp(0.1), height);
    }

    /// `CameraControllerExplore` (0x0076FA3A): the party height starts at 0, and `EaseTacticalHeight` (0x00770030) eases
    /// from there: the first step toward a party at 10 m goes 10 / `PARTY_EASE` x dt of the way, not all of it.
    #[test]
    fn camera_controller_explore_0x0076f890_eases_the_party_height_up_from_0() {
        let mut cam = Camera::default();
        assert_eq!(cam.party_z, Some(0.0));
        let dt = 1.0 / 60.0;
        let party = [(Vec3::new(0.0, 0.0, 10.0), true)];
        cam.step_party_height(&party, dt);
        let z = cam.party_z.unwrap();
        assert!((z - 10.0 / PARTY_EASE * dt).abs() < 1e-4, "{z}");
        assert!(z < 10.0);
    }

    /// `ResetBehind` (JNZ 0x00771025): a reset in the close view keeps the new camera's 0 to ease from; in the tactical
    /// view it snaps, and the next step is at the party's height.
    #[test]
    fn camera_controller_explore_0x0076f890_a_close_reset_keeps_the_0_to_ease() {
        let party = [(Vec3::new(0.0, 0.0, 10.0), true)];
        let mut close = Camera::default();
        close.target_entered(0.0, 1.75, &party);
        assert_eq!(close.party_z, Some(0.0));
        close.step_party_height(&party, 1.0 / 60.0);
        assert!(close.party_z.unwrap() < 10.0);
        let mut tactical = Camera {
            tactical_view: true,
            ..Camera::default()
        };
        tactical.target_entered(0.0, 1.75, &party);
        tactical.step_party_height(&party, 1.0 / 60.0);
        assert_eq!(tactical.party_z, Some(10.0));
    }

    /// `GameModeController::RequestCameraReset` (0x006949C0) sets the reset byte (+0x25 := 1 at 0x006949CE), not a toggle:
    /// a reset asked twice before the controller's update is the one reset (`ResetBehind` 0x00770FF0) as asked once.
    #[test]
    fn request_camera_reset_0x006949c0_asked_twice_is_one_reset() {
        let party = [(Vec3::new(0.0, 0.0, 10.0), true)];
        for tactical_view in [false, true] {
            let start = Camera {
                tactical_view,
                yaw: 0.4,
                party_z: Some(3.0),
                ..Camera::default()
            };
            let mut once = start.clone();
            once.target_entered(1.0, 1.75, &party);
            let mut twice = start.clone();
            twice.target_entered(1.0, 1.75, &party);
            twice.target_entered(1.0, 1.75, &party);
            assert_eq!(format!("{once:?}"), format!("{twice:?}"), "tactical {tactical_view}");
        }
    }

    /// `ResetBehind` (0x00770FF0): outside the tactical view (+0x90 not 1, JNZ 0x00771025) `EaseTacticalHeight` is not
    /// called and the party's height stays as it was, a party far from it notwithstanding.
    #[test]
    fn reset_behind_0x00770ff0_keeps_the_party_height_outside_the_tactical_view() {
        let party = [(Vec3::new(0.0, 0.0, 10.0), true)];
        let mut cam = Camera {
            party_z: Some(3.0),
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &party);
        assert_eq!(cam.party_z, Some(3.0));
    }

    /// `ResetBehind` (0x00771027..0x00771041): in the tactical view the party's height is eased with a step of 65505 s,
    /// so it is on the party's goal at once, before any frame's step.
    #[test]
    fn reset_behind_0x00770ff0_snaps_the_party_height_in_the_tactical_view() {
        let party = [(Vec3::new(0.0, 0.0, 10.0), true), (Vec3::new(2.0, 0.0, 4.0), false)];
        // The members' mean, 7, is over the highest's 10 less the margin ([`PARTY_MARGIN`], about 3.54).
        let goal = 7.0;
        assert_eq!(party_height(&party), Some(goal));
        let mut cam = Camera {
            tactical_view: true,
            party_z: Some(3.0),
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &party);
        let z = cam.party_z.unwrap();
        assert!((z - goal).abs() < 1e-5, "{z} against {goal}");
    }

    /// `ResetBehind` in the tactical view with no active party (`CollectActivePartyMembers` 0x00770E80 empty):
    /// `EaseTacticalHeight` (0x00770030) has no goal and leaves the height as it was.
    #[test]
    fn reset_behind_0x00770ff0_keeps_the_party_height_with_no_members() {
        let mut cam = Camera {
            tactical_view: true,
            party_z: Some(3.0),
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &[]);
        assert_eq!(cam.party_z, Some(3.0));
    }

    /// `ResetBehind` (0x00770FF6 -> `CameraControllerBase::ResetBehind` 0x007EE9A0 -> `TurnBehind` 0x007EE880): the yaw
    /// puts the camera behind the creature, its way out from the creature the opposite of the creature's forward.
    #[test]
    fn reset_behind_0x00770ff0_turns_the_yaw_behind_the_creature() {
        for facing in [0.0f32, 1.0, -2.0, 3.0] {
            let mut cam = Camera {
                yaw: 0.4,
                ..Camera::default()
            };
            cam.target_entered(facing, 1.75, &[]);
            let forward = (-facing.sin(), facing.cos());
            assert!((cam.yaw.cos() + forward.0).abs() < 1e-5, "facing {facing}");
            assert!((cam.yaw.sin() + forward.1).abs() < 1e-5, "facing {facing}");
        }
    }

    /// `TurnBehind` (0x007EE880): the bearing plus 270 is wrapped into 0..360 (`Angle::Wrap` 0x004EDD70 with 0 and 360), so
    /// the yaw is never negative: facing +y (bearing 0) is 270 degrees, not -90; facing +x (bearing -90) is 180, not -180;
    /// facing -y (bearing 180) is 450 brought back to 90.
    #[test]
    fn turn_behind_0x007ee880_wraps_the_yaw_into_a_turn() {
        let close = |forward: Vec3, degrees: f32| {
            let yaw = turn_behind(forward);
            assert!((0.0..=std::f32::consts::TAU).contains(&yaw), "{forward:?} {yaw}");
            assert!((yaw - degrees.to_radians()).abs() < 1e-4, "{forward:?} {yaw}");
        };
        close(Vec3::new(0.0, 1.0, 0.0), 270.0);
        close(Vec3::new(1.0, 0.0, 0.0), 180.0);
        close(Vec3::new(0.0, -1.0, 0.0), 90.0);
        close(Vec3::new(-1.0, -1.0, 0.0), 45.0);
    }

    /// `TurnBehind` (0x007EE880): the wrapped degrees are turned to radians by the double at 0x00AF14C0 (`FMUL`
    /// 0x007EE8D2), not by pi / 180, and rounded to a float.
    #[test]
    fn turn_behind_0x007ee880_turns_degrees_by_the_exes_double() {
        let yaw = turn_behind(Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(yaw, (270.0 * crate::math::angle::RADIANS_PER_DEGREE) as f32);
        assert_ne!(yaw, 270.0f32.to_radians());
    }

    /// `ResetBehind` (0x007EE9A0 -> `TurnBehind` 0x007EE880, `CameraRig::SetYaw` 0x006C2B90): the reset writes the turned
    /// yaw over whatever the yaw was.
    #[test]
    fn reset_behind_0x007ee9a0_writes_turn_behinds_yaw() {
        for was in [0.4f32, -2.0, 5.0] {
            let mut cam = Camera {
                yaw: was,
                ..Camera::default()
            };
            cam.target_entered(0.0, 1.75, &[]);
            assert_eq!(cam.yaw, turn_behind(Vec3::new(0.0, 1.0, 0.0)), "was {was}");
        }
    }

    /// `ResetBehind` (0x00771004 -> `ClearPan` 0x0076EC00): the pan, its height and a grab's drag offset are zeroed.
    #[test]
    fn reset_behind_0x00770ff0_clears_the_pan() {
        let mut cam = Camera {
            pan: Vec2::new(3.0, -2.0),
            pan_rise: 1.5,
            grab: Some(([100, 50], Vec2::new(1.0, 1.0))),
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &[]);
        assert_eq!(cam.pan, Vec2::ZERO);
        assert_eq!(cam.pan_rise, 0.0);
        assert_eq!(cam.grab, Some(([100, 50], Vec2::ZERO)));
    }

    /// `ResetBehind` (0x0077100C..0x00771010, `CameraRig::SetCollisionMode(0, true)` 0x006C2890 -> `ClearPullIn`
    /// 0x006C2350): the pull-in (+0x34) and its release speed (+0x38) are zeroed.
    #[test]
    fn reset_behind_0x00770ff0_clears_the_pull_in() {
        let mut cam = Camera {
            pull: 2.0,
            release: 7.0,
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &[]);
        assert_eq!((cam.pull, cam.release), (0.0, 0.0));
    }

    /// `ResetBehind` (0x00770FF0): none of its calls writes the zoom: the setting and the eased zoom stay as they were.
    #[test]
    fn reset_behind_0x00770ff0_keeps_the_zoom() {
        let mut cam = Camera {
            zoom: 0.3,
            setting: -0.6,
            ..Camera::default()
        };
        cam.target_entered(0.0, 1.75, &[]);
        assert_eq!((cam.zoom, cam.setting), (0.3, -0.6));
    }

    /// `BeginFade` (0x006C60F0): the controller's slot +0x14 (`SyncZoomToScene` 0x0076FD70, the CALL at 0x006C611B) puts
    /// the scene's zoom on the setting, its speed none, and the setting stays.
    #[test]
    fn begin_fade_0x006c60f0_syncs_the_zoom_to_the_setting() {
        let mut cam = Camera {
            zoom: 0.3,
            setting: 0.8,
            zoom_speed: 1.5,
            ..Camera::default()
        };
        cam.begin_fade(0.0, 1.75, &[], Vec3::ZERO);
        assert_eq!((cam.zoom, cam.setting, cam.zoom_speed), (0.8, 0.8, 0.0));
    }

    /// `BeginFade` (0x006C6117, then the update's 0x007EEB7C): the reset byte set, the update resets the view behind the
    /// creature: the yaw `TurnBehind`'s, the pan and the pull-in cleared, the pivot's height the creature's.
    #[test]
    fn begin_fade_0x006c60f0_resets_the_view_behind_the_creature() {
        for facing in [0.0f32, 1.0, -2.0] {
            let mut cam = Camera {
                yaw: 0.4,
                pan: Vec2::new(3.0, -2.0),
                pan_rise: 1.5,
                pull: 2.0,
                release: 7.0,
                ..Camera::default()
            };
            cam.begin_fade(facing, 1.6, &[], Vec3::ZERO);
            assert_eq!(
                cam.yaw,
                turn_behind(Vec3::new(-facing.sin(), facing.cos(), 0.0)),
                "facing {facing}"
            );
            assert_eq!((cam.pan, cam.pan_rise), (Vec2::ZERO, 0.0));
            assert_eq!((cam.pull, cam.release), (0.0, 0.0));
            assert_eq!(cam.height, 1.6);
        }
    }

    /// `BeginFade` (0x006C612E): the update's `UpdateFocus` steps the focus's ease and its height ramp by [`FADE_STEP`]
    /// (the float at 0x00B07ECC), which ends both: the next frame's focus is the creature's place and the pivot's height
    /// the camera's, with no ease from where a switch of control began.
    #[test]
    fn begin_fade_0x006c60f0_ends_the_focus_ease_and_its_height_ramp() {
        let live = Vec3::new(10.0, 20.0, 1.0);
        let mut cam = Camera {
            easing: Some((Vec3::new(4.0, 5.0, 0.0), 0.1, 0.5)),
            eased_at: Some(Vec3::new(4.5, 6.0, 0.0)),
            height_ramp: Some((1.0, 0.1, 0.5)),
            ramped: 1.1,
            ..Camera::default()
        };
        cam.begin_fade(0.0, 1.75, &[], live);
        assert_eq!(cam.easing, None);
        assert_eq!(cam.height_ramp, None);
        assert_eq!(cam.eased_at, Some(live), "the ease's place is where it ended");
        assert_eq!(cam.ramped, 1.75);
        assert_eq!(cam.get_pivot_offset(), 1.75);
        assert_eq!(cam.update_focus(live, 1.0 / 60.0), live);
    }

    /// `BeginFade` with no ease running: the step starts none and the reset stands as `ResetBehind` (0x00770FF0) left it.
    #[test]
    fn begin_fade_0x006c60f0_starts_no_ease() {
        let mut cam = Camera::default();
        cam.begin_fade(0.0, 1.75, &[], Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((cam.easing, cam.height_ramp, cam.eased_at), (None, None, None));
    }

    /// `BeginFade`'s update (0x007EEB7C -> `ResetBehind` 0x00770FF0, 0x00771027..0x00771041): in the tactical view the
    /// party's height is on the party's at once; in the close view it stays.
    #[test]
    fn begin_fade_0x006c60f0_snaps_the_party_height_in_the_tactical_view_alone() {
        let party = [(Vec3::new(0.0, 0.0, 10.0), true)];
        let mut tactical = Camera {
            tactical_view: true,
            party_z: Some(3.0),
            ..Camera::default()
        };
        tactical.begin_fade(0.0, 1.75, &party, Vec3::ZERO);
        assert_eq!(tactical.party_z, party_height(&party));
        let mut close = Camera {
            party_z: Some(3.0),
            ..Camera::default()
        };
        close.begin_fade(0.0, 1.75, &party, Vec3::ZERO);
        assert_eq!(close.party_z, Some(3.0));
    }

    /// `BeginFade`'s base update (0x007EEB70) does not step a script's pending zoom with the fade's step (the compare with
    /// 65505 at 0x007EEC38): the request and the setting stay for the frames after.
    #[test]
    fn begin_fade_0x006c60f0_leaves_a_pending_zoom() {
        let mut cam = Camera {
            setting: 0.2,
            zoom_pending: Some(-1.0),
            ..Camera::default()
        };
        cam.begin_fade(0.0, 1.75, &[], Vec3::ZERO);
        assert_eq!((cam.setting, cam.zoom_pending), (0.2, Some(-1.0)));
    }

    /// `ResetBehind` (PUSH 0x1 at 0x00771015 -> `UpdateRoofFade` 0x0076F5A0): with the reset the fade lands on the test's
    /// answer at once, a fade under way toward it included, rather than over [`ROOF_FADE`].
    #[test]
    fn reset_behind_0x00770ff0_sets_the_roof_fade_at_once() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, ROOF_FADE / 4.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        let mut fade = RoofFade::default();
        fade.follow(false, true, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `CameraControllerExplore::Update` (0x007714BF..0x007714CD): the wheel's step is MouseZoomSensitivity x
    /// [`ZOOM_STEP`] (0x00C0E008): a notch at a sensitivity of 3 moves the setting by 3 x 0.05.
    #[test]
    fn camera_controller_explore_update_0x007714b0_a_notch_is_the_sensitivity_times_the_step() {
        let mut cam = Camera {
            zoom: 1.0,
            setting: 0.0,
            ..Camera::default()
        };
        let input = ZoomInput {
            notches: 1.0,
            sensitivity: 3.0,
            dialogue: false,
        };
        cam.zoom_frame(input, None, 1.0 / 60.0);
        assert_eq!(cam.setting, 3.0 * ZOOM_STEP);
    }

    /// `CameraControllerExplore::Update` calls the view switch (0x007714E9) before the base update's zoom input
    /// (0x007714F8): a setting under the close view's zoom, with the eased zoom under it too, snaps to -1 first, and the
    /// frame's notch then moves it from -1.
    #[test]
    fn camera_controller_explore_update_0x007714b0_switches_the_view_before_the_input() {
        let mut cam = Camera {
            zoom: 0.4,
            setting: 0.4,
            tactical_view: false,
            ..Camera::default()
        };
        let input = ZoomInput {
            notches: 1.0,
            ..NO_INPUT
        };
        cam.zoom_frame(input, None, 1.0 / 60.0);
        assert!(cam.tactical_view);
        assert_eq!(cam.setting, -1.0 + 1.0 * NO_INPUT.sensitivity * ZOOM_STEP);
    }

    /// `CameraControllerExplore::Update` (PUSH 0 at 0x00771513): its `UpdateRoofFade` is not immediate: a change of the
    /// cutoff test's answer starts a fade over [`ROOF_FADE`] (0x00C0E040), which leaves the value where it was, passes
    /// between the ends and lands once the length has run.
    #[test]
    fn camera_controller_explore_update_0x007714b0_fades_the_roofs_over_the_fades_length() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5BD, 0x0076F5FD) from the update: with the test's answer as last set (+0x9C) no new fade
    /// starts, so a fade under way runs on from where it is and lands on time.
    #[test]
    fn camera_controller_explore_update_0x007714b0_an_unchanged_answer_starts_no_fade() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, ROOF_FADE / 2.0);
        let half = fade.value;
        fade.follow(true, false, 0.0);
        assert_eq!(fade.value, half);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `CameraControllerExplore::Update` (0x007714D0..0x007714DF) writes the controller's radii every frame, the close
    /// one from 0x00C0E010 and the far one from 0x00C0E00C: the orbit's radius is the close one with the zoom all the way
    /// in and the far one all the way out.
    #[test]
    fn camera_controller_explore_update_0x007714b0_the_radii_are_the_close_and_the_far_distance() {
        let close = Camera {
            zoom: 1.0,
            ..Camera::default()
        };
        assert_eq!(close.get_orbit_radius(), CLOSE_RADIUS);
        let far = Camera {
            zoom: -1.0,
            ..Camera::default()
        };
        assert_eq!(far.get_orbit_radius(), FAR_RADIUS);
    }

    /// `CameraControllerExplore::Update` calls `ReleaseBlockedTactical` (0x00771525) after the base update's input
    /// (0x007714F8): the input's `OnZoomChanged` blocks a tactical view whose place is in the level and takes the setting
    /// back to the close view's zoom, and the release that follows sends it to the tactical end once the wide test is
    /// clear.
    #[test]
    fn camera_controller_explore_update_0x007714b0_releases_the_block_after_the_input() {
        let mut cam = tactical_zoom();
        cam.zoom_blocked = true;
        cam.zoom_frame(NO_INPUT, Some(&Solid(false)), 1.0 / 60.0);
        assert!(cam.view_blocked);
        assert_eq!(cam.setting, CLOSE_VIEW_ZOOM);
        cam.release_blocked_tactical(Some(&Solid(false)));
        assert!(!cam.view_blocked);
        assert_eq!(cam.setting, -1.0);
    }

    /// Fixture: a camera for `UpdateFocus` with the given eased zoom, a pan of (1, 2), a pan height of 1 and the party's
    /// height at 9.
    fn focus_camera(zoom: f32) -> Camera {
        Camera {
            zoom,
            setting: zoom,
            pan: Vec2::new(1.0, 2.0),
            pan_rise: 1.0,
            party_z: Some(9.0),
            ..Camera::default()
        }
    }

    /// Fixture: the controlled creature's place.
    const FOCUS_LIVE: Vec3 = Vec3::new(4.0, 0.0, 2.0);

    /// `UpdateFocus` (0x007712C7..0x007712D8): while the ease runs after its step the focus is the ease's place, the pan,
    /// its height and the party's height left out, whatever the zoom.
    #[test]
    fn update_focus_0x00771250_is_the_eases_place_while_it_runs() {
        for zoom in [1.0, -1.0] {
            let mut cam = Camera {
                easing: Some((Vec3::ZERO, 0.0, 1.0)),
                ..focus_camera(zoom)
            };
            let focus = cam.update_focus(FOCUS_LIVE, 0.5);
            // Halfway through the sine ease: halfway from the start to the creature.
            assert!(
                focus.distance(Vec3::new(2.0, 0.0, 1.0)) < 1e-5,
                "zoom {zoom}: {focus:?}"
            );
            assert_eq!(cam.eased_at, Some(focus));
        }
    }

    /// `UpdateFocus` reads the ease's flag (+0x188, 0x007712C7) after `StepFocusEase` (0x007712C2): an ease that ends with
    /// this frame's step gives the creature's place with the pan, not the ease's end.
    #[test]
    fn update_focus_0x00771250_an_ease_ending_this_frame_gives_the_creature_and_pan() {
        let mut cam = Camera {
            easing: Some((Vec3::ZERO, 0.9, 1.0)),
            ..focus_camera(1.0)
        };
        let focus = cam.update_focus(FOCUS_LIVE, 0.2);
        assert_eq!(cam.easing, None);
        assert_eq!(focus, Vec3::new(5.0, 2.0, 3.0));
    }

    /// `UpdateFocus` with no ease at or above `CLOSE_VIEW_ZOOM` (JNZ 0x00771317 taken): the creature's place plus the
    /// focus offset (`GetFocusOffset` 0x0076EBB0: the pan and its height), the party's height not blended in.
    #[test]
    fn update_focus_0x00771250_close_view_is_the_creature_plus_the_offset() {
        for zoom in [CLOSE_VIEW_ZOOM, 1.0] {
            let mut cam = focus_camera(zoom);
            assert_eq!(
                cam.update_focus(FOCUS_LIVE, 0.1),
                Vec3::new(5.0, 2.0, 3.0),
                "zoom {zoom}"
            );
        }
    }

    /// `UpdateFocus` (0x0077131D..0x0077133E) under `CLOSE_VIEW_ZOOM`: the height is (1 - t) x (creature + pan height) +
    /// party x t, t = `GetViewBlend(true)`; x and y keep the pan. At the tactical end (t = 1) it is the party's height; at
    /// -0.25 (t = 0.5) the mean of 3 and 9.
    #[test]
    fn update_focus_0x00771250_blends_the_height_toward_the_party_under_the_close_view() {
        let mut tactical = focus_camera(-1.0);
        assert_eq!(tactical.update_focus(FOCUS_LIVE, 0.1), Vec3::new(5.0, 2.0, 9.0));
        let mut mid = focus_camera(-0.25);
        assert_eq!(mid.toward_tactical(), 0.5);
        assert_eq!(mid.update_focus(FOCUS_LIVE, 0.1), Vec3::new(5.0, 2.0, 6.0));
    }

    /// `UpdateFocus` (0x007712FD, `Zoom` 0x007EE7E0): the blend is the eased zoom's, not the setting's.
    #[test]
    fn update_focus_0x00771250_blends_by_the_eased_zoom_not_the_setting() {
        let mut close = Camera {
            setting: -1.0,
            ..focus_camera(1.0)
        };
        assert_eq!(close.update_focus(FOCUS_LIVE, 0.1).z, 3.0);
        let mut far = Camera {
            setting: 1.0,
            ..focus_camera(-1.0)
        };
        assert_eq!(far.update_focus(FOCUS_LIVE, 0.1).z, 9.0);
    }

    /// `UpdateFocus` (0x0077130A..0x00771317): a NaN eased zoom compares unordered and skips the blend.
    #[test]
    fn update_focus_0x00771250_a_nan_zoom_skips_the_blend() {
        let mut cam = focus_camera(f32::NAN);
        assert_eq!(cam.update_focus(FOCUS_LIVE, 0.1), Vec3::new(5.0, 2.0, 3.0));
    }

    /// `UpdateFocus` (0x00771479..0x0077148F): the focus is kept (+0x70, copied to the stream viewer's +0xC0) and the
    /// creature's place is the last target's (+0x80).
    #[test]
    fn update_focus_0x00771250_keeps_the_focus_and_the_creatures_place() {
        let mut cam = Camera {
            focus: None,
            target_was: None,
            ..focus_camera(1.0)
        };
        let focus = cam.update_focus(FOCUS_LIVE, 0.1);
        assert_eq!(cam.focus, Some(focus));
        assert_eq!(cam.target_was, Some(Vec2::new(4.0, 0.0)));
    }

    /// `GameModeExplore::HandleMessage_CameraZoomInMessage` (0x0070BD70 over `AddWheelZoomIn` 0x007EDB60, the ADD at
    /// 0x007EDB81): each message adds one notch toward the close view, so two in a frame are two.
    #[test]
    fn handle_message_camera_zoom_in_message_0x0070bd70_adds_one_notch() {
        assert_eq!(wheel_notch(1.0, false), 1.0);
        let frame: f32 = [1.0, 1.0].iter().map(|&n| wheel_notch(n, false)).sum();
        assert_eq!(frame, 2.0);
    }

    /// `AddWheelZoomIn` (0x007EDB7F): while input 23 (`ControlCameraZoomIn`) is down the message adds nothing.
    #[test]
    fn handle_message_camera_zoom_in_message_0x0070bd70_adds_nothing_while_the_zoom_in_key_is_down() {
        assert_eq!(wheel_notch(1.0, true), 0.0);
    }

    /// The notch's move (`CameraControllerExplore::Update` 0x007714B0): the setting goes toward the close view by
    /// MouseZoomSensitivity x 0.05 a notch, a tenth at the default 2.
    #[test]
    fn handle_message_camera_zoom_in_message_0x0070bd70_a_notch_is_the_sensitivity_times_the_step() {
        for sensitivity in [2.0, 1.0] {
            let mut cam = Camera {
                zoom: 1.0,
                setting: 0.5,
                ..Camera::default()
            };
            let notches = wheel_notch(1.0, false);
            cam.zoom_frame(
                ZoomInput {
                    notches,
                    sensitivity,
                    ..NO_INPUT
                },
                None,
                1.0 / 60.0,
            );
            assert!(
                (cam.setting - (0.5 + sensitivity * ZOOM_STEP)).abs() < 1e-6,
                "sensitivity {sensitivity}"
            );
        }
        assert_eq!(2.0 * ZOOM_STEP, 0.1);
    }

    /// The handler is `GameModeExplore`'s, which combat inherits: the message is allowed by the explore and combat modes'
    /// groups and no other (input/tables.rs), so a dialogue or a screen drops it.
    #[test]
    fn handle_message_camera_zoom_in_message_0x0070bd70_is_explore_and_combats_alone() {
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::Group;
        let allowed = |group: Group| {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, group);
            modes.allows_text("CameraZoomInMessage")
        };
        assert!(allowed(Group::GameModeExplore));
        assert!(allowed(Group::GameModeCombat));
        assert!(!allowed(Group::GameModeDialog));
        assert!(!allowed(Group::GameModeGUI));
        assert!(!allowed(Group::GameModeCutscene));
    }

    /// `GameModeExplore::HandleMessage_CameraZoomOutMessage` (0x0070BD90 over `AddWheelZoomOut` 0x007EDB90, the ADD of
    /// -1 at 0x007EDBB1): each message adds one notch toward the far view, so two in a frame are minus two.
    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_adds_one_notch_out() {
        assert_eq!(wheel_notch(-1.0, false), -1.0);
        let frame: f32 = [-1.0, -1.0].iter().map(|&n| wheel_notch(n, false)).sum();
        assert_eq!(frame, -2.0);
    }

    /// `AddWheelZoomOut` (0x007EDB99-0x007EDBAF) tests input 23, the zoom-in key, not the zoom-out key: while the zoom-in
    /// key is down the out notch adds nothing, and an in and an out notch in a frame cancel only while it is up.
    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_gives_way_to_the_zoom_in_key() {
        assert_eq!(crate::input::tables::NumberedInput::ControlCameraZoomIn as u8, 0x17);
        assert_eq!(wheel_notch(-1.0, true), 0.0);
        let mixed = |held| wheel_notch(1.0, held) + wheel_notch(-1.0, held) + wheel_notch(-1.0, held);
        assert_eq!(mixed(false), -1.0);
        assert_eq!(mixed(true), 0.0);
    }

    /// The out notch's move (`CameraControllerExplore::Update` 0x007714B0): the setting goes toward the far view by
    /// MouseZoomSensitivity x 0.05 a notch.
    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_a_notch_moves_the_setting_out() {
        let mut cam = Camera {
            zoom: 0.0,
            setting: 0.5,
            ..Camera::default()
        };
        cam.zoom_frame(
            ZoomInput {
                notches: wheel_notch(-1.0, false),
                sensitivity: 2.0,
                ..NO_INPUT
            },
            None,
            1.0 / 60.0,
        );
        assert!((cam.setting - (0.5 - 2.0 * ZOOM_STEP)).abs() < 1e-6, "{}", cam.setting);
    }

    /// The out message is allowed by the explore and combat modes' groups and no other (input/tables.rs).
    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_is_explore_and_combats_alone() {
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::Group;
        let allowed = |group: Group| {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, group);
            modes.allows_text("CameraZoomOutMessage")
        };
        assert!(allowed(Group::GameModeExplore));
        assert!(allowed(Group::GameModeCombat));
        assert!(!allowed(Group::GameModeDialog));
        assert!(!allowed(Group::GameModeGUI));
        assert!(!allowed(Group::GameModeCutscene));
    }

    /// `AddWheelZoomIn/Out` (0x007EDB60, 0x007EDB90): the wheel does nothing while the zoom-in key is held.
    #[test]
    fn the_wheel_gives_way_to_the_zoom_in_key() {
        assert_eq!((wheel_notch(1.0, false), wheel_notch(-1.0, false)), (1.0, -1.0));
        assert_eq!((wheel_notch(1.0, true), wheel_notch(-1.0, true)), (0.0, 0.0));
    }

    /// `CameraControllerBase::AddWheelZoomIn` (0x007EDB60): with the zoom-in key (input 23) up, a zoom-in message adds
    /// one notch toward the close view (the ADD at 0x007EDB81).
    #[test]
    fn add_wheel_zoom_in_0x007edb60_adds_one_notch_with_the_key_up() {
        assert_eq!(wheel_notch(1.0, false), 1.0);
    }

    /// `AddWheelZoomIn` (JNZ 0x007EDB7F): with the zoom-in key down the message adds nothing.
    #[test]
    fn add_wheel_zoom_in_0x007edb60_adds_nothing_with_the_key_down() {
        assert_eq!(wheel_notch(1.0, true), 0.0);
    }

    /// `AddWheelZoomIn` adds to the count (+0x44) each message, and the frame's update moves the setting by the count
    /// times MouseZoomSensitivity times [`ZOOM_STEP`]: three messages in a frame at a sensitivity of 2 move it by
    /// 3 x 2 x 0.05.
    #[test]
    fn add_wheel_zoom_in_0x007edb60_the_frames_notches_move_the_setting() {
        let notches: f32 = (0..3).map(|_| wheel_notch(1.0, false)).sum();
        assert_eq!(notches, 3.0);
        let mut cam = Camera {
            zoom: 1.0,
            setting: 0.0,
            ..Camera::default()
        };
        let input = ZoomInput {
            notches,
            sensitivity: 2.0,
            dialogue: false,
        };
        cam.zoom_frame(input, None, 1.0 / 60.0);
        assert_eq!(cam.setting, 3.0 * 2.0 * ZOOM_STEP);
    }

    /// A shake dies away to nothing by its end, and a second one asked for while it runs is refused
    /// (`CameraRig::StartShake` 0x006C2390, `CameraRigShake::Update` 0x006C2440).
    #[test]
    fn a_camera_shake_fades_out_and_is_not_restarted_while_it_runs() {
        let mut shake = CameraShake::default();
        assert!(shake.start([20.0, 20.0], [1.0, 1.0], 1.0));
        shake.update(0.1);
        assert!(!shake.start([5.0, 5.0], [9.0, 9.0], 2.0), "refused while running");
        let early = shake.offset();
        assert!(early.x.abs() + early.y.abs() > 0.0);
        for _ in 0..30 {
            shake.update(0.1);
        }
        let last = shake.offset();
        assert!(
            !shake.running() && last.x.abs() + last.y.abs() < 0.2,
            "dies away to almost nothing"
        );
        assert!(shake.start([5.0, 5.0], [9.0, 9.0], 2.0), "taken once it is over");
    }

    /// `CameraRig::StartShake` (0x006C2390): while time is under the length the start is refused, false, and the running
    /// shake keeps its frequencies, amplitudes, length, time and offset.
    #[test]
    fn a_shake_asked_for_while_one_runs_is_refused_and_changes_nothing() {
        let mut shake = CameraShake::default();
        assert!(shake.start([2.0, 3.0], [0.5, 0.25], 1.0));
        shake.update(0.1);
        shake.update(0.1);
        let before = shake;
        assert!(!shake.start([7.0, 8.0], [4.0, 5.0], 3.0));
        assert_eq!(shake, before);
    }

    /// `StartShake` with none running (a fresh rig, 0 and 0, or a shake that is over) is true and takes the new frequencies,
    /// amplitudes and length.
    #[test]
    fn a_shake_with_none_running_is_taken_with_its_values() {
        let mut shake = CameraShake::default();
        assert!(!shake.running());
        assert!(shake.start([2.0, 3.0], [0.5, 0.25], 1.0));
        assert!(shake.running());
        shake.update(0.0);
        assert_eq!(shake.offset(), Vec3::new(0.0, 0.25, 0.0));
        shake.update(0.1);
        shake.update(0.0);
        let at = shake.offset();
        assert!((at.x - (0.2f32).sin() * 0.5 * 0.9).abs() < 1e-6, "{at:?}");
        assert!((at.y - (0.3f32).cos() * 0.25 * 0.9).abs() < 1e-6, "{at:?}");
        for _ in 0..20 {
            shake.update(0.1);
        }
        assert!(!shake.running());
        assert!(shake.start([4.0, 0.0], [1.0, 2.0], 2.0));
        shake.update(0.0);
        assert_eq!(shake.offset(), Vec3::new(0.0, 2.0, 0.0));
        shake.update(MANAGER_STEP);
        shake.update(0.0);
        let p = MANAGER_STEP / 2.0;
        let at = shake.offset();
        assert!((at.x - (4.0 * p).sin() * (1.0 - p)).abs() < 1e-6, "{at:?}");
        assert!((at.y - 2.0 * (1.0 - p)).abs() < 1e-6, "{at:?}");
    }

    /// `StartShake` sets time to 0: the new shake runs its whole length from the start and refuses others meanwhile.
    #[test]
    fn a_taken_shake_runs_its_whole_length_from_the_start() {
        let mut shake = CameraShake::default();
        assert!(shake.start([1.0, 1.0], [1.0, 1.0], 0.2));
        for _ in 0..4 {
            shake.update(0.1);
        }
        assert!(!shake.running());
        assert!(shake.start([1.0, 1.0], [1.0, 1.0], 0.5));
        for _ in 0..4 {
            shake.update(0.1);
            assert!(shake.running());
            assert!(!shake.start([9.0, 9.0], [9.0, 9.0], 9.0));
        }
        for _ in 0..2 {
            shake.update(0.1);
        }
        assert!(!shake.running());
    }

    /// `CameraRigShake::Update` (0x006C2440, the JNZ at 0x006C2459): with the time not short of the length, nothing changes,
    /// neither for a rig that never shook nor for a shake that is over.
    #[test]
    fn update_0x006c2440_does_nothing_with_no_shake_running() {
        let mut never = CameraShake::default();
        never.update(0.1);
        assert_eq!(never, CameraShake::default());
        let mut over = CameraShake::default();
        assert!(over.start([1.0, 2.0], [3.0, 4.0], 0.1));
        over.update(0.1);
        over.update(0.1);
        assert!(!over.running());
        let before = over;
        over.update(0.1);
        assert_eq!(over, before);
    }

    /// `CameraRigShake::Update` (0x006C24A0..0x006C2503): x = sin(f_x p) a_x (1 - p), y = cos(f_y p) a_y (1 - p), z = 0, for
    /// the progress before the step: the first update reads p = 0, the second p = 0.1 of the 1 s.
    #[test]
    fn update_0x006c2440_offset_is_of_the_progress_before_the_step() {
        let mut shake = CameraShake::default();
        assert!(shake.start([3.0, 5.0], [2.0, 4.0], 1.0));
        shake.update(0.1);
        assert_eq!(shake.offset(), Vec3::new(0.0, 4.0, 0.0));
        shake.update(0.1);
        let at = shake.offset();
        assert!((at.x - (0.3f32).sin() * 2.0 * 0.9).abs() < 1e-6, "{at:?}");
        assert!((at.y - (0.5f32).cos() * 4.0 * 0.9).abs() < 1e-6, "{at:?}");
        assert_eq!(at.z, 0.0);
    }

    /// `CameraRigShake::Update` (0x006C2506..0x006C250C) adds the frame's time after the offset: three steps of 0.1 take a
    /// 0.25 s shake past its length, the third's offset still of the progress 0.8.
    #[test]
    fn update_0x006c2440_adds_the_frames_time_after_the_offset() {
        let mut shake = CameraShake::default();
        assert!(shake.start([0.0, 0.0], [0.0, 1.0], 0.25));
        shake.update(0.1);
        shake.update(0.1);
        assert!(shake.running());
        assert!((shake.offset().y - 0.6).abs() < 1e-6, "{:?}", shake.offset());
        shake.update(0.1);
        assert!(!shake.running());
        assert!((shake.offset().y - 0.2).abs() < 1e-6, "{:?}", shake.offset());
    }

    /// A shake stepped past its length stops running with the offset it last made: `CameraRigShake::Update` (0x006C2440)
    /// zeroes it only in its end branch, which a time already past the length never reaches.
    #[test]
    fn update_0x006c2440_a_shake_stepped_past_its_end_keeps_its_last_offset() {
        let mut shake = CameraShake::default();
        assert!(shake.start([0.0, 0.0], [0.0, 1.0], 0.25));
        for _ in 0..3 {
            shake.update(0.1);
        }
        let last = shake.offset();
        assert!(!shake.running());
        assert!(last.y > 0.1, "{last:?}");
        for _ in 0..3 {
            shake.update(0.1);
        }
        assert_eq!(shake.offset(), last);
    }

    /// `CameraRig::Update` (0x006C4C82) caps the frame's time at the manager's step (0x00C038F4) before the shake's update:
    /// a 10 s frame moves a 1 s shake on by `MANAGER_STEP` only.
    #[test]
    fn update_0x006c2440_steps_at_most_the_managers_step() {
        let mut shake = CameraShake::default();
        assert!(shake.start([1.0, 0.0], [1.0, 0.0], 1.0));
        shake.update(10.0);
        assert!(shake.running());
        shake.update(0.0);
        let p = MANAGER_STEP;
        let at = shake.offset();
        assert!((at.x - p.sin() * (1.0 - p)).abs() < 1e-6, "{at:?}");
    }

    /// Fixture: a camera shake effect of `ms` milliseconds (+0x2C) with its own floats.
    fn shake_effect(ms: i32, floats: &[f32]) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            duration: ms as f32 / crate::ai::ai_slice::MS_PER_SECOND,
            floats: floats.to_vec(),
            ..Default::default()
        }
    }

    /// `CCObject::ApplyCameraShake` (0x00695FE0) hands floats 0 and 1 as the frequencies and 2 and 3 as the amplitudes, in
    /// that order (0x00696020..0x0069603F, `CameraRig::StartShake` 0x006C2390).
    #[test]
    fn apply_camera_shake_0x00695fe0_hands_the_floats_in_order() {
        let mut applied = CameraShake::default();
        let mut started = CameraShake::default();
        assert!(applied.apply_camera_shake(&shake_effect(1000, &[2.0, 3.0, 0.5, 0.25])));
        assert!(started.start([2.0, 3.0], [0.5, 0.25], 1.0));
        assert_eq!(applied, started);
        // The second update reads the progress 0.1 of the 1 s: x is float 0 as frequency and float 2 as amplitude, y floats
        // 1 and 3, each faded by 0.9 (`CameraRigShake::Update` 0x006C2440).
        applied.update(0.1);
        applied.update(0.1);
        let at = applied.offset();
        assert!((at.x - (2.0f32 * 0.1).sin() * 0.5 * 0.9).abs() < 1e-5, "{at:?}");
        assert!((at.y - (3.0f32 * 0.1).cos() * 0.25 * 0.9).abs() < 1e-5, "{at:?}");
    }

    /// The shake lasts the effect's +0x2C milliseconds over 1000 (`StartCameraShake` 0x0079D4E8): 1500 ms runs 1.5 s.
    #[test]
    fn apply_camera_shake_0x00695fe0_lasts_the_effects_length() {
        let mut shake = CameraShake::default();
        assert!(shake.apply_camera_shake(&shake_effect(1500, &[1.0, 1.0, 1.0, 1.0])));
        for _ in 0..14 {
            shake.update(0.1);
        }
        assert!(shake.running(), "still running at 1.4 s");
        for _ in 0..2 {
            shake.update(0.1);
        }
        assert!(!shake.running(), "over past 1.5 s");
    }

    /// A float the effect has not reads 0.0 (`CDataArrays::GetFloat` 0x00A5A250's `FLDZ` at 0x00A5A279): one float gives the x
    /// frequency alone, none gives a shake of zeros, and either is still started.
    #[test]
    fn apply_camera_shake_0x00695fe0_a_missing_float_is_0() {
        let mut one = CameraShake::default();
        let mut expected = CameraShake::default();
        assert!(one.apply_camera_shake(&shake_effect(1000, &[2.0])));
        assert!(expected.start([2.0, 0.0], [0.0, 0.0], 1.0));
        assert_eq!(one, expected);
        let mut none = CameraShake::default();
        let mut zeros = CameraShake::default();
        assert!(none.apply_camera_shake(&shake_effect(1000, &[])));
        assert!(zeros.start([0.0, 0.0], [0.0, 0.0], 1.0));
        assert_eq!(none, zeros);
    }

    /// The floats are the effect's own (GetFloat on the effect itself, 0x00695FEE), not its engine arguments (+0x54).
    #[test]
    fn apply_camera_shake_0x00695fe0_reads_the_effects_own_floats() {
        let mut e = shake_effect(1000, &[1.0, 2.0, 3.0, 4.0]);
        e.engine.floats = vec![9.0, 9.0, 9.0, 9.0];
        let mut applied = CameraShake::default();
        let mut expected = CameraShake::default();
        assert!(applied.apply_camera_shake(&e));
        assert!(expected.start([1.0, 2.0], [3.0, 4.0], 1.0));
        assert_eq!(applied, expected);
    }

    /// A second shake applied while the first runs is refused by `StartShake` (0x006C2390) and changes nothing; once the first
    /// is over the next is taken.
    #[test]
    fn apply_camera_shake_0x00695fe0_is_refused_while_a_shake_runs() {
        let mut shake = CameraShake::default();
        assert!(shake.apply_camera_shake(&shake_effect(500, &[1.0, 1.0, 1.0, 1.0])));
        shake.update(0.1);
        let before = shake;
        assert!(!shake.apply_camera_shake(&shake_effect(2000, &[7.0, 7.0, 7.0, 7.0])));
        assert_eq!(shake, before);
        for _ in 0..5 {
            shake.update(0.1);
        }
        assert!(!shake.running());
        assert!(shake.apply_camera_shake(&shake_effect(2000, &[7.0, 7.0, 7.0, 7.0])));
        assert!(shake.running());
    }

    /// `StartShake` stores nothing at the offset (+0x20): taken or refused, the offset is the last update's until the next.
    #[test]
    fn a_start_leaves_the_offset_as_it_was() {
        let mut shake = CameraShake::default();
        assert!(shake.start([0.0, 0.0], [0.0, 1.0], 0.2));
        shake.update(0.1);
        shake.update(0.1);
        let last = shake.offset();
        assert!(!shake.running());
        assert!((last.y - 0.5).abs() < 1e-6, "{last:?}");
        assert!(shake.start([3.0, 3.0], [5.0, 5.0], 1.0));
        assert_eq!(shake.offset(), last);
        shake.update(0.1);
        let running = shake.offset();
        assert!(!shake.start([0.0, 0.0], [9.0, 9.0], 1.0));
        assert_eq!(shake.offset(), running);
    }

    /// `CameraRig::GetShakeOffset` (0x006C23E0) reads the shake's +0x20, what `CameraRigShake::Update` last wrote there: each
    /// update's offset in turn, and reads between updates see the same one.
    #[test]
    fn the_shake_offset_is_the_last_update_s() {
        let mut shake = CameraShake::default();
        assert!(shake.start([1.0, 2.0], [0.5, 0.25], 1.0));
        shake.update(0.1);
        assert_eq!(shake.offset(), Vec3::new(0.0, 0.25, 0.0));
        shake.update(0.1);
        let p = 0.1f32;
        let at = shake.offset();
        assert!((at.x - (1.0 * p).sin() * 0.5 * (1.0 - p)).abs() < 1e-6, "{at:?}");
        assert!((at.y - (2.0 * p).cos() * 0.25 * (1.0 - p)).abs() < 1e-6, "{at:?}");
        assert_eq!(shake.offset(), at);
    }

    /// `CameraRig::GetShakeOffset` (0x006C23E0) on a rig that never shook: the offset is zero.
    #[test]
    fn the_shake_offset_of_a_rig_never_shaken_is_zero() {
        assert_eq!(CameraShake::default().offset(), Vec3::ZERO);
    }

    /// `Rect::ContainsPointWithMargin` (0x0070A9B0, JL at 0x0070A9C4): x at left + marginX is inside, one short of it is not.
    #[test]
    fn a_point_on_the_low_x_bound_is_inside() {
        assert!(contains_point_with_margin(
            [0.0; 2],
            [800.0, 400.0],
            [10.0, 200.0],
            [10.0, 0.0]
        ));
        assert!(!contains_point_with_margin(
            [0.0; 2],
            [800.0, 400.0],
            [9.0, 200.0],
            [10.0, 0.0]
        ));
    }

    /// 0x0070A9B0 (JGE at 0x0070A9CF): x at left + width - marginX is outside, one short of it is inside.
    #[test]
    fn a_point_on_the_high_x_bound_is_outside() {
        assert!(!contains_point_with_margin(
            [0.0; 2],
            [800.0, 400.0],
            [790.0, 200.0],
            [10.0, 0.0]
        ));
        assert!(contains_point_with_margin(
            [0.0; 2],
            [800.0, 400.0],
            [789.0, 200.0],
            [10.0, 0.0]
        ));
    }

    /// 0x0070A9B0 (JL at 0x0070A9E0, JGE at 0x0070A9EB): y at top + marginY is inside, at top + height - marginY outside.
    #[test]
    fn the_y_bounds_are_inclusive_low_and_exclusive_high() {
        let inside = |y: f32| contains_point_with_margin([0.0; 2], [800.0, 400.0], [400.0, y], [0.0, 20.0]);
        assert!(inside(20.0));
        assert!(!inside(19.0));
        assert!(!inside(380.0));
        assert!(inside(379.0));
    }

    /// 0x0070A9B0: marginX (the second argument) moves only the x bounds and marginY (the third) only the y bounds, each in
    /// from both ends.
    #[test]
    fn each_margin_moves_only_its_own_axis_from_both_ends() {
        let inside = |p: [f32; 2]| contains_point_with_margin([0.0; 2], [800.0, 400.0], p, [10.0, 20.0]);
        assert!(inside([15.0, 200.0]), "x past 10, though short of 20");
        assert!(!inside([400.0, 15.0]), "y short of 20, though past 10");
        assert!(inside([785.0, 200.0]), "x short of 790");
        assert!(!inside([400.0, 385.0]), "y past 380");
    }

    /// 0x0070A9B0: the bounds run from the rect's left (+0) and top (+4), its width (+8) and height (+0xC) measured from them.
    #[test]
    fn the_bounds_are_offset_by_the_rects_origin() {
        let inside = |p: [f32; 2]| contains_point_with_margin([100.0, 50.0], [800.0, 400.0], p, [10.0, 20.0]);
        assert!(inside([110.0, 200.0]));
        assert!(!inside([109.0, 200.0]));
        assert!(!inside([890.0, 200.0]));
        assert!(inside([889.0, 200.0]));
        assert!(inside([400.0, 70.0]));
        assert!(!inside([400.0, 69.0]));
        assert!(!inside([400.0, 430.0]));
        assert!(inside([400.0, 429.0]));
    }

    /// 0x0070A9B0: true only with all four bounds held; any one failing alone, on either axis, gives false.
    #[test]
    fn any_one_bound_failing_gives_false() {
        let inside = |p: [f32; 2]| contains_point_with_margin([0.0; 2], [100.0, 100.0], p, [10.0, 10.0]);
        assert!(inside([50.0, 50.0]));
        assert!(!inside([5.0, 50.0]));
        assert!(!inside([95.0, 50.0]));
        assert!(!inside([50.0, 5.0]));
        assert!(!inside([50.0, 95.0]));
    }

    /// 0x0070A9B0 with no margins, as `RebuildDragSelection` calls it (0 and 0 pushed at 0x007123A7, 0x007123A9) with the
    /// drag's box in whole pixels: width + left is the far corner itself (0x0070A9C6..0x0070A9CB, ints), so the near
    /// corner's pixel is inside, the last pixel short of the far corner is inside, and the far corner's on either axis is not.
    #[test]
    fn without_margins_the_far_bound_is_the_far_corner_itself() {
        let (near, far) = ([1237.0, 613.0], [1911.0, 1079.0]);
        let size = [far[0] - near[0], far[1] - near[1]];
        let inside = |p: [f32; 2]| contains_point_with_margin(near, size, p, [0.0; 2]);
        assert!(inside(near));
        assert!(inside([far[0] - 1.0, far[1] - 1.0]));
        assert!(!inside([far[0], far[1] - 1.0]));
        assert!(!inside([far[0] - 1.0, far[1]]));
        assert!(!inside([near[0] - 1.0, near[1]]));
        assert!(!inside([near[0], near[1] - 1.0]));
    }

    /// `World::IsObjectOnScreen` (0x007C4D20) tests the pixel against the client rect from 0 by 0x0070A9B0: a pixel on the
    /// margin is on the screen, one on the size less the margin is not, on each axis.
    #[test]
    fn on_screen_holds_a_pixel_on_the_margin_and_not_one_on_the_size_less_it() {
        let view = View {
            at: Vec3::ZERO,
            height: 0.0,
            radius: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            fov: 1.0,
            near: AREA_NEAR,
            size: [800.0, 400.0],
            focus_z: 0.0,
            space: 0.0,
        };
        let frame = Frame::looking_at(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        let half = (view.fov / 2.0).tan();
        // One metre ahead, at the fraction `u` of the half-width right and `k` of the half-height up: pixel
        // ((u + 1) / 2 * 800, (1 - k) / 2 * 400).
        let at = |u: f32, k: f32| Vec3::new(u * (half * 2.0), 1.0, k * half);
        let margin = [200.0, 100.0];
        assert!(view.on_screen(&frame, at(-0.5, 0.0), margin), "x 200");
        assert!(!view.on_screen(&frame, at(0.5, 0.0), margin), "x 600");
        assert!(view.on_screen(&frame, at(0.0, 0.5), margin), "y 100");
        assert!(!view.on_screen(&frame, at(0.0, -0.5), margin), "y 300");
    }

    /// An 800 by 400 client, a 1 radian field of view, the camera at the origin looking along +y.
    fn screen_view() -> (View, Frame) {
        let view = View {
            at: Vec3::ZERO,
            height: 0.0,
            radius: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            fov: 1.0,
            near: AREA_NEAR,
            size: [800.0, 400.0],
            focus_z: 0.0,
            space: 0.0,
        };
        (view, Frame::looking_at(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)))
    }

    /// `IsObjectOnScreen` (0x007C4D20) takes the projection's in-front flag (0x007C4DD2), which is clip z at or past 0
    /// (`ICameraInternal::ProjectToScreen` 0x00465BB0, 0x00465C5A): a point ahead of the eye but nearer than the near plane
    /// is not on the screen, though its pixel is the client's middle.
    #[test]
    fn is_object_on_screen_drops_a_point_nearer_than_the_near_plane() {
        let (view, frame) = screen_view();
        assert!(!view.on_screen(&frame, Vec3::new(0.0, AREA_NEAR / 2.0, 0.0), [0.0; 2]));
        assert!(view.on_screen(&frame, Vec3::new(0.0, 1.0, 0.0), [0.0; 2]));
        // Behind the eye: not on the screen.
        assert!(!view.on_screen(&frame, Vec3::new(0.0, -1.0, 0.0), [0.0; 2]));
    }

    /// `ProjectToScreen`'s flag is set for clip z above 0 or equal to it (0x00465C5C-0x00465C67): a point on the near plane
    /// is in front.
    #[test]
    fn is_object_on_screen_holds_a_point_on_the_near_plane() {
        let (view, frame) = screen_view();
        assert!(view.on_screen(&frame, Vec3::new(0.0, AREA_NEAR, 0.0), [0.0; 2]));
    }

    /// `IsObjectOnScreen` tests the integer pixel (`ProjectToScreenInt` 0x00465700, `_ftol2_sse` 0x008E34F0 truncating
    /// toward zero): a point half a pixel left of or above the client is at pixel 0 and on the screen; a pixel and a half
    /// out it is at -1 and not.
    #[test]
    fn is_object_on_screen_truncates_the_pixel_toward_zero() {
        let (view, frame) = screen_view();
        let half = (view.fov / 2.0).tan();
        // One metre ahead at pixel (px, py): x = (px / 400 - 1) * half * 2 (the aspect), z = (1 - py / 200) * half.
        let at = |px: f32, py: f32| Vec3::new((px / 400.0 - 1.0) * half * 2.0, 1.0, (1.0 - py / 200.0) * half);
        assert!(view.on_screen(&frame, at(-0.5, 200.0), [0.0; 2]), "x -0.5");
        assert!(!view.on_screen(&frame, at(-1.5, 200.0), [0.0; 2]), "x -1.5");
        assert!(view.on_screen(&frame, at(400.0, -0.5), [0.0; 2]), "y -0.5");
        assert!(!view.on_screen(&frame, at(400.0, -1.5), [0.0; 2]), "y -1.5");
        // Not rounded: a quarter pixel short of the right or bottom edge is the last whole pixel, inside.
        assert!(view.on_screen(&frame, at(799.75, 200.0), [0.0; 2]), "x 799.75");
        assert!(!view.on_screen(&frame, at(800.25, 200.0), [0.0; 2]), "x 800.25");
        assert!(view.on_screen(&frame, at(400.0, 399.75), [0.0; 2]), "y 399.75");
        assert!(!view.on_screen(&frame, at(400.0, 400.25), [0.0; 2]), "y 400.25");
    }

    /// One metre ahead of [`screen_view`] at the pixel (`px`, `py`), y down.
    /// `ObjectScreenPosition` (0x0076EBE0) gives `IsObjectOnScreen` margins of 0 (0x0076EBE8, 0x0076EBEA): the whole client
    /// counts, a pixel at either edge inside it on the screen and one past it not, where any margin would drop the edge.
    #[test]
    fn object_screen_position_0x0076ebe0_counts_the_whole_client() {
        let (view, frame) = screen_view();
        for (px, py) in [(0.25, 200.0), (799.75, 200.0), (400.0, 0.25), (400.0, 399.75)] {
            let p = screen_point(&view, px, py);
            assert!(view.on_screen(&frame, p, NO_MARGIN), "({px}, {py})");
            assert!(!view.on_screen(&frame, p, [1.0, 1.0]), "({px}, {py}) with a margin");
        }
        for (px, py) in [(800.25, 200.0), (400.0, 400.25)] {
            assert!(
                !view.on_screen(&frame, screen_point(&view, px, py), NO_MARGIN),
                "({px}, {py})"
            );
        }
    }

    /// `ObjectScreenPosition` (0x0076EBE0) passes its caller's offset on, added to the object's place (0x007C4D59): a
    /// member just past the screen's edge whose push toward the last focus (`PartyInView` 0x00770230) brings it on counts;
    /// with no offset (`KeepInView`'s, 0x00770E66) the creature's own place is tested.
    #[test]
    fn object_screen_position_0x0076ebe0_tests_the_place_with_the_offset() {
        let view = tactical_view(Vec3::new(1000.0, 1000.0, 0.0));
        let trial = Vec2::ZERO;
        let last = Vec2::new(0.0, -10.0);
        let frame = view.camera(trial);
        assert!(view.on_screen(&frame, Vec3::ZERO, NO_MARGIN));
        let mut edge = 0.0;
        while view.on_screen(&frame, Vec3::new(0.0, edge, 0.0), NO_MARGIN) {
            edge += 0.05;
            assert!(edge < 100.0, "no edge found");
        }
        let member = Vec3::new(0.0, edge + 0.3, 0.0);
        assert!(!view.on_screen(&frame, member, NO_MARGIN));
        assert!(view.party_in_view(last, Some(trial), &[(member, true)], &[MEMBER_SPACE]));
        // With no trial there is no offset: on the same camera the member's own place is not on the screen.
        assert!(!view.party_in_view(trial, None, &[(member, true)], &[MEMBER_SPACE]));

        // `KeepInView` with no hostile target: holds still only while the creature's own place is off the screen.
        let alone = Watched {
            members: vec![],
            spaces: vec![],
            hostile_targets: vec![],
        };
        let near = tactical_view(Vec3::ZERO);
        assert!(!near.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &alone));
        assert!(view.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &alone));
    }

    /// A tactical view whose creature stands far off (1000, 1000), and the first y along x 0 that the camera at the origin
    /// does not show, found in 1 cm steps.
    fn far_creature_and_edge() -> (View, f32) {
        let view = tactical_view(Vec3::new(1000.0, 1000.0, 0.0));
        let frame = view.camera(Vec2::ZERO);
        let mut edge = 0.0;
        while view.on_screen(&frame, Vec3::new(0.0, edge, 0.0), NO_MARGIN) {
            edge += 0.01;
            assert!(edge < 100.0, "no edge found");
        }
        (view, edge)
    }

    /// `PartyInView` 0x00770230 (0x007702DC..0x00770332): the creature on the screen answers true, with no member at all.
    #[test]
    fn party_in_view_0x00770230_the_creature_on_the_screen_is_enough() {
        let view = tactical_view(Vec3::ZERO);
        assert!(view.party_in_view(Vec2::ZERO, None, &[], &[]));
    }

    /// `PartyInView` (0x0077033D..0x007703CD): with the creature off the screen, any member on it answers true, wherever
    /// it stands in the list.
    #[test]
    fn party_in_view_0x00770230_a_member_on_the_screen_answers_true() {
        let (view, _) = far_creature_and_edge();
        let off = (Vec3::new(500.0, 500.0, 0.0), true);
        let on = (Vec3::ZERO, false);
        let spaces = [MEMBER_SPACE; 2];
        assert!(view.party_in_view(Vec2::ZERO, None, &[off, on], &spaces));
        assert!(view.party_in_view(Vec2::ZERO, None, &[on, off], &spaces));
    }

    /// `PartyInView` (0x007703E5): the creature off the screen and every member off it, or no member, answers false.
    #[test]
    fn party_in_view_0x00770230_no_one_on_the_screen_answers_false() {
        let (view, _) = far_creature_and_edge();
        assert!(!view.party_in_view(Vec2::ZERO, None, &[], &[]));
        let off = [
            (Vec3::new(500.0, 500.0, 0.0), true),
            (Vec3::new(-500.0, 0.0, 0.0), true),
        ];
        assert!(!view.party_in_view(Vec2::ZERO, None, &off, &[MEMBER_SPACE; 2]));
    }

    /// `PartyInView` (0x0077023E): with no trial offset there is no push: a member just past the edge is off the screen,
    /// however wide it is.
    #[test]
    fn party_in_view_0x00770230_no_trial_pushes_nothing() {
        let (view, edge) = far_creature_and_edge();
        let member = (Vec3::new(0.0, edge + 0.1, 0.0), true);
        assert!(!view.party_in_view(Vec2::ZERO, None, &[member], &[10.0]));
    }

    /// `PartyInView` (0x007702E8..0x0077031F): with a trial focus each one is pushed its PersonalSpace and `MEMBER_MARGIN`
    /// toward the last focus: a member past the edge by less than that counts, by more it does not, and a wider member is
    /// pushed further.
    #[test]
    fn party_in_view_0x00770230_a_trial_pushes_each_its_space_and_the_margin() {
        let (view, edge) = far_creature_and_edge();
        let reach = MEMBER_SPACE + MEMBER_MARGIN;
        let last = Vec2::new(0.0, -10.0);
        let at = |past: f32, space: f32| {
            view.party_in_view(
                last,
                Some(Vec2::ZERO),
                &[(Vec3::new(0.0, edge + past, 0.0), true)],
                &[space],
            )
        };
        assert!(at(reach - 0.05, MEMBER_SPACE));
        assert!(!at(reach + 0.05, MEMBER_SPACE));
        assert!(at(reach + 0.05, MEMBER_SPACE + 0.1));
    }

    /// `PartyInView` (0x0077028A..0x007702CC): the way is normalised, so the push is the same however far the last focus
    /// is from the trial.
    #[test]
    fn party_in_view_0x00770230_the_push_does_not_grow_with_the_way() {
        let (view, edge) = far_creature_and_edge();
        let reach = MEMBER_SPACE + MEMBER_MARGIN;
        let at = |last: Vec2, past: f32| {
            view.party_in_view(
                last,
                Some(Vec2::ZERO),
                &[(Vec3::new(0.0, edge + past, 0.0), true)],
                &[MEMBER_SPACE],
            )
        };
        for last in [Vec2::new(0.0, -1.0), Vec2::new(0.0, -100.0)] {
            assert!(at(last, reach - 0.05), "{last:?}");
            assert!(!at(last, reach + 0.05), "{last:?}");
        }
    }

    /// `PartyInView` (0x007702B5..0x007702C0): a way no longer than `MIN_WAY` (the trial at the last focus) pushes
    /// nothing: the member is tested at its own place.
    #[test]
    fn party_in_view_0x00770230_a_way_too_short_pushes_nothing() {
        let (view, edge) = far_creature_and_edge();
        let member = (Vec3::new(0.0, edge + 0.1, 0.0), true);
        assert!(!view.party_in_view(Vec2::ZERO, Some(Vec2::ZERO), &[member], &[10.0]));
        assert!(view.party_in_view(Vec2::ZERO, Some(Vec2::ZERO), &[(Vec3::ZERO, true)], &[MEMBER_SPACE]));
    }

    /// `PlayerPan` (0x007703F0) on `PartyInView`'s answer for the trial pan: a pan that would leave no one on the screen is
    /// dropped, and its grab anchored again at the cursor.
    #[test]
    fn party_in_view_0x00770230_decides_player_pans_trial() {
        let held = Vec2::new(1.0, 0.0);
        let lost = panned(None, false, held, Vec2::new(0.0, 200.0));
        assert_eq!(lost.pan, held);
        assert_eq!(lost.grab, Some((PAN_CURSOR, held)));
        let kept = panned(None, false, held, Vec2::new(1.0, 3.0));
        assert_eq!(kept.pan, Vec2::new(1.0, 3.0));
        assert!(kept.grab.is_some());
    }

    fn screen_point(view: &View, px: f32, py: f32) -> Vec3 {
        let half = (view.fov / 2.0).tan();
        Vec3::new((px / 400.0 - 1.0) * half * 2.0, 1.0, (1.0 - py / 200.0) * half)
    }

    /// `ProjectToScreenInt` (0x00465700) gives the whole pixel of the camera's own projection (`ProjectToScreen` through
    /// the vtable at 0x0046571A): the margin test (0x0070A9B0) sees the projected pixel, so a point a quarter pixel past a
    /// margin is on the screen and one a quarter pixel short of it is not, on each side.
    #[test]
    fn on_screen_tests_the_whole_pixel_the_camera_projects() {
        let (view, frame) = screen_view();
        let margin = [250.0, 100.0];
        assert!(
            view.on_screen(&frame, screen_point(&view, 250.25, 200.0), margin),
            "x 250.25"
        );
        assert!(
            !view.on_screen(&frame, screen_point(&view, 249.75, 200.0), margin),
            "x 249.75"
        );
        assert!(
            view.on_screen(&frame, screen_point(&view, 549.75, 200.0), margin),
            "x 549.75"
        );
        assert!(
            !view.on_screen(&frame, screen_point(&view, 550.25, 200.0), margin),
            "x 550.25"
        );
        assert!(
            view.on_screen(&frame, screen_point(&view, 400.0, 100.25), margin),
            "y 100.25"
        );
        assert!(
            !view.on_screen(&frame, screen_point(&view, 400.0, 99.75), margin),
            "y 99.75"
        );
        assert!(
            view.on_screen(&frame, screen_point(&view, 400.0, 299.75), margin),
            "y 299.75"
        );
        assert!(
            !view.on_screen(&frame, screen_point(&view, 400.0, 300.25), margin),
            "y 300.25"
        );
    }

    /// `ProjectToScreenInt` (0x00465700) cuts x from the projection's first output (0x0046571C) and y from its second
    /// (0x00465725), each on its own: on the 800 by 400 client a pixel at x 799 is inside though 799 is past the height,
    /// and one at y 399 is inside with x anywhere across the width.
    #[test]
    fn on_screen_takes_x_and_y_each_from_its_own_axis() {
        let (view, frame) = screen_view();
        assert!(
            view.on_screen(&frame, screen_point(&view, 799.5, 10.0), [0.0; 2]),
            "(799.5, 10)"
        );
        assert!(
            view.on_screen(&frame, screen_point(&view, 10.0, 399.5), [0.0; 2]),
            "(10, 399.5)"
        );
        assert!(
            view.on_screen(&frame, screen_point(&view, 600.0, 399.5), [0.0; 2]),
            "(600, 399.5)"
        );
        assert!(
            !view.on_screen(&frame, screen_point(&view, 10.0, 600.0), [0.0; 2]),
            "(10, 600)"
        );
    }

    /// `ICameraInternal::ProjectToScreen` (0x00465BB0) tests only that clip z is not below 0 (0x00465C5A), with no upper
    /// bound: a point however far past the far plane is still in front.
    #[test]
    fn project_to_screen_holds_a_point_past_the_far_plane_in_front() {
        let (view, frame) = screen_view();
        assert!(view.on_screen(&frame, Vec3::new(0.0, 1.0e6, 0.0), [0.0; 2]));
    }

    /// `ProjectToScreen`'s in-front test is against the camera's own near plane (the projection at +0x40): with a near
    /// plane of 1, a point half a metre ahead is not in front and one at 1 is.
    #[test]
    fn project_to_screen_takes_the_cameras_own_near_plane() {
        let (mut view, frame) = screen_view();
        view.near = 1.0;
        assert!(!view.on_screen(&frame, Vec3::new(0.0, 0.5, 0.0), [0.0; 2]));
        assert!(view.on_screen(&frame, Vec3::new(0.0, 1.0, 0.0), [0.0; 2]));
    }

    /// `ProjectToScreen` puts x = (ndc.x * 0.5 + 0.5) * width (0x00465C8F-0x00465CA3): ndc x -1 is pixel 0, inside the
    /// client, and ndc x 1 is the width, outside it; the middle is inside.
    #[test]
    fn project_to_screen_maps_ndc_x_minus_one_to_the_left_edge_and_one_to_the_width() {
        let (view, frame) = screen_view();
        let half = (view.fov / 2.0).tan();
        let aspect = view.size[0] / view.size[1];
        let at = |ndc: f32| Vec3::new(ndc * half * aspect, 1.0, 0.0);
        assert!(view.on_screen(&frame, at(-1.0), [0.0; 2]), "ndc x -1: pixel 0");
        assert!(view.on_screen(&frame, at(0.0), [0.0; 2]), "ndc x 0: the middle");
        assert!(!view.on_screen(&frame, at(1.0), [0.0; 2]), "ndc x 1: pixel 800");
        // Pixel 0 is short of any margin.
        assert!(
            !view.on_screen(&frame, at(-1.0), [1.0, 0.0]),
            "ndc x -1 under a margin of 1"
        );
    }

    /// `ProjectToScreen` puts y = (0.5 - ndc.y * 0.5) * height (0x00465CB6-0x00465CCB), y down: ndc y 1 (the top of the
    /// view) is pixel 0, inside the client, and ndc y -1 (the bottom) is the height, outside it.
    #[test]
    fn project_to_screen_maps_ndc_y_one_to_the_top_and_minus_one_to_the_height() {
        let (view, frame) = screen_view();
        let half = (view.fov / 2.0).tan();
        let at = |ndc: f32| Vec3::new(0.0, 1.0, ndc * half);
        assert!(view.on_screen(&frame, at(1.0), [0.0; 2]), "ndc y 1: pixel 0");
        assert!(!view.on_screen(&frame, at(-1.0), [0.0; 2]), "ndc y -1: pixel 400");
        assert!(
            !view.on_screen(&frame, at(1.0), [0.0, 1.0]),
            "ndc y 1 under a margin of 1"
        );
    }

    /// `KeepInView` (0x00770BB0) gives the selected members a quarter of the width only when the move projects
    /// (`Vector3::ProjectOnto` 0x0076EA20, 0x00770C7A) onto the camera's right with a length above 0: a move along the
    /// forward alone leaves a member in the outer quarter of the width holding the view, one with any part along the right
    /// does not, and so the creature on the screen makes the view follow.
    #[test]
    fn only_a_move_projecting_onto_the_right_narrows_the_selected_members_width() {
        let view = tactical_view(Vec3::ZERO);
        let frame = view.camera(Vec2::ZERO);
        let quarter = [
            (view.size[0] * SELECTED_MARGIN).trunc(),
            (view.size[1] * SELECTED_MARGIN).trunc(),
        ];
        let member = (0..400)
            .map(|i| Vec3::new(0.0, i as f32 * 0.25, 0.0))
            .find(|&p| {
                view.on_screen(&frame, p, [0.0, quarter[1]]) && !view.on_screen(&frame, p, [quarter[0], quarter[1]])
            })
            .expect("a point on the screen in the outer quarter of the width");
        let watched = Watched {
            members: vec![(member, true)],
            spaces: vec![MEMBER_SPACE],
            hostile_targets: vec![Vec3::ZERO],
        };
        let (forward, right) = (flat_forward(view.yaw), flat_right(view.yaw));
        assert!(
            view.keeps_in_view(Vec2::ZERO, forward, &watched),
            "along the forward only"
        );
        assert!(view.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &watched), "no move");
        assert!(!view.keeps_in_view(Vec2::ZERO, right, &watched), "along the right");
        let both = forward + right;
        assert!(
            !view.keeps_in_view(Vec2::ZERO, both, &watched),
            "partly along the right"
        );
    }

    /// The flat test camera of [`screen_view`] (at the origin looking along y, the creature at the screen's middle) with a
    /// client of `size`.
    fn centre_view(size: [f32; 2]) -> View {
        let mut view = screen_view().0;
        view.size = size;
        view.at = pixel_point(&view, size[0] / 2.0, size[1] / 2.0);
        view
    }

    /// The point a metre ahead that `view`'s camera puts at the pixel (`px`, `py`) of its client.
    fn pixel_point(view: &View, px: f32, py: f32) -> Vec3 {
        let half = (view.fov / 2.0).tan();
        let aspect = view.size[0] / view.size[1];
        Vec3::new(
            (px / view.size[0] * 2.0 - 1.0) * half * aspect,
            1.0,
            (1.0 - py / view.size[1] * 2.0) * half,
        )
    }

    /// `KeepInView` (0x00770BB0) with only `hostile_targets` and no members: as the creature is on the screen, it holds
    /// still exactly when `IsHostileTargetInCentre` answers true.
    fn hostile_in_centre(view: &View, hostile_targets: Vec<Vec3>) -> bool {
        let watched = Watched {
            hostile_targets,
            ..Watched::default()
        };
        view.keeps_in_view(Vec2::ZERO, Vec2::ZERO, &watched)
    }

    /// `IsHostileTargetInCentre` 0x00770A10: a hostile target inside the margins answers true (0x00770B78), and with no
    /// selected member `KeepInView` holds the view still though the creature is on the screen.
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_a_target_in_the_margins_holds() {
        let view = centre_view([800.0, 400.0]);
        assert!(hostile_in_centre(&view, vec![pixel_point(&view, 400.0, 200.0)]));
        assert!(hostile_in_centre(&view, vec![pixel_point(&view, 300.0, 150.0)]));
    }

    /// `IsHostileTargetInCentre` 0x00770A10: a target on the screen in the outer band of the width or of the height
    /// (`IsObjectOnScreen` with the margins, 0x00770B67) does not count.
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_the_outer_band_does_not_count() {
        let view = centre_view([800.0, 400.0]);
        let frame = view.camera(Vec2::ZERO);
        for (px, py) in [(100.5, 200.5), (700.5, 200.5), (400.5, 50.5), (400.5, 350.5)] {
            let p = pixel_point(&view, px, py);
            assert!(view.on_screen(&frame, p, NO_MARGIN), "({px}, {py}) on the screen");
            assert!(!hostile_in_centre(&view, vec![p]), "({px}, {py})");
        }
    }

    /// `IsHostileTargetInCentre` 0x00770A10: the margins are the width and height times `HOSTILE_MARGIN`, each cut to a
    /// whole pixel (`_ftol2_sse`, 0x00770B00 and 0x00770B0B): on a client of 801 by 401 they are 264 and 132, so pixel
    /// 264 across and 132 down are inside and 263 and 131 are not.
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_the_margins_are_whole_pixels() {
        let view = centre_view([801.0, 401.0]);
        assert_eq!(
            [(801.0 * HOSTILE_MARGIN).trunc(), (401.0 * HOSTILE_MARGIN).trunc()],
            [264.0, 132.0]
        );
        assert!(
            hostile_in_centre(&view, vec![pixel_point(&view, 264.25, 200.5)]),
            "x 264"
        );
        assert!(
            !hostile_in_centre(&view, vec![pixel_point(&view, 263.75, 200.5)]),
            "x 263"
        );
        assert!(
            hostile_in_centre(&view, vec![pixel_point(&view, 400.5, 132.25)]),
            "y 132"
        );
        assert!(
            !hostile_in_centre(&view, vec![pixel_point(&view, 400.5, 131.75)]),
            "y 131"
        );
    }

    /// `IsHostileTargetInCentre` 0x00770A10: no target, or none in the margins, answers false (0x00770B7C), and
    /// `KeepInView` follows the creature on the screen.
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_none_in_the_margins_follows() {
        let view = centre_view([800.0, 400.0]);
        assert!(!hostile_in_centre(&view, vec![]));
        let off = vec![Vec3::new(0.0, -5.0, 0.0), pixel_point(&view, 10.5, 10.5)];
        assert!(!hostile_in_centre(&view, off));
    }

    /// `IsHostileTargetInCentre` 0x00770A10: one target in the margins is enough, wherever it is in the list (the loop
    /// leaves at the first, 0x00770B71).
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_one_target_is_enough() {
        let view = centre_view([800.0, 400.0]);
        let (behind, centre) = (Vec3::new(0.0, -5.0, 0.0), pixel_point(&view, 400.0, 200.0));
        assert!(hostile_in_centre(&view, vec![behind, centre]));
        assert!(hostile_in_centre(&view, vec![centre, behind]));
    }

    /// `IsCreatureHostile` (0x0064B900), the test each target passes: a creature of a hostile group counts, one of the
    /// leader's own group does not, and an object that is not a creature never does.
    #[test]
    fn is_hostile_target_in_centre_0x00770a10_only_hostile_creatures_count() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let mut add = |kind, group: i32| {
            let o = world.add(kind, "o", "o", world.module(), Vec3::ZERO);
            world.get_mut(o).unwrap().state.insert("group", group);
            o
        };
        let leader = add(ObjectType::Creature, 0);
        let foe = add(ObjectType::Creature, 1);
        let friend = add(ObjectType::Creature, 0);
        let crate_ = add(ObjectType::Placeable, 1);
        assert!(crate::game::combat::hostile_to(&world, leader, foe));
        assert!(!crate::game::combat::hostile_to(&world, leader, friend));
        assert!(!crate::game::combat::hostile_to(&world, leader, crate_));
    }

    use super::{CursorClip, Platform, WindowMessage};

    fn platform(full_screen: bool, clipped: bool) -> Platform {
        Platform { full_screen, clipped }
    }

    /// Full screen (+0x5F set): `PumpMessages` (0x004147D5) calls vtable +0x2C, `ClipCursorToWindow` 0x00413900, which
    /// clips the cursor to the window's client area (0x0041398E) and marks the clip (+0x5D, 0x00413995).
    #[test]
    fn full_screen_confines_the_cursor_to_the_window_each_frame() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        assert!(p.clipped);
        // Every frame again, not only the first.
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        assert!(p.clipped);
    }

    /// With the cursor held (+0x5E), `ClipCursorToWindow` keeps the rect for the hold's release (0x00413971) and applies
    /// no clip, but still marks it (+0x5D, 0x0041397E).
    #[test]
    fn full_screen_with_the_cursor_held_applies_no_clip_but_marks_it() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert!(p.clipped);
    }

    /// Not full screen: vtable +0x30, `UnclipCursor` 0x004139A0, lets go of the platform's own clip (`ClipCursor(NULL)`)
    /// and clears the mark.
    #[test]
    fn windowed_lets_go_of_the_platforms_clip() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::None));
        assert!(!p.clipped);
    }

    /// Not full screen, the cursor held: `UnclipCursor` releases nothing (the `CMP [+0x5E]` skips `ClipCursor`), so the
    /// orbit's lock stays, but the mark is cleared.
    #[test]
    fn windowed_with_the_cursor_held_keeps_the_hold_and_clears_the_mark() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// Not full screen and nothing clipped by the platform: `UnclipCursor` does nothing, so a frame does not touch the
    /// cursor's grab (a grab made elsewhere is not released).
    #[test]
    fn windowed_with_nothing_clipped_leaves_the_cursor_alone() {
        let mut p = platform(false, false);
        assert_eq!(p.pump_cursor(false), None);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// The hold and the clip together: a clip marked during a hold is applied on the first frame after the hold ends, and
    /// a windowed frame after a full-screen clip lets it go once only.
    #[test]
    fn a_clip_marked_while_held_is_applied_once_the_hold_ends() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        p.full_screen = false;
        assert_eq!(p.pump_cursor(false), Some(CursorClip::None));
        assert_eq!(p.pump_cursor(false), None);
    }

    /// `HoldCursor` 0x00414630 with +0x5E already set jumps to the end (0x00414636-0x0041463A): no clip, no
    /// ShowCursor, nothing written; no hold is taken and the byte stays set.
    #[test]
    fn holding_a_held_cursor_takes_no_hold() {
        for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = platform(full_screen, clipped);
            let mut held = true;
            assert!(!p.hold_cursor(&mut held));
            assert!(held);
            assert_eq!(p, platform(full_screen, clipped));
        }
    }

    /// Not held: the clip, the hidden cursor and +0x5E = 1 (0x004146C3-0x004146F4), whatever the platform's own clip
    /// (+0x5D) and full screen (+0x5F), which the function reads nowhere and leaves as they are.
    #[test]
    fn holding_marks_the_hold_whatever_the_platforms_clip() {
        for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = platform(full_screen, clipped);
            let mut held = false;
            assert!(p.hold_cursor(&mut held));
            assert!(held);
            assert_eq!(p, platform(full_screen, clipped));
        }
    }

    /// The gate reads the byte the hold wrote: a second call takes nothing, and after `ReleaseCursor` (0x00414700)
    /// clears +0x5E the hold is taken again.
    #[test]
    fn a_hold_is_taken_once_until_its_release() {
        let p = platform(false, false);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert!(!p.hold_cursor(&mut held));
        assert!(!p.hold_cursor(&mut held));
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
        assert!(p.hold_cursor(&mut held));
        assert!(held);
    }

    /// `SetHeldCursorPoint` (0x0087DF00) given -1, -1 (0x004146C9-0x004146E7): the device's point, the client's before
    /// the hold, reads -1, -1 once it is taken, whatever the window's cursor (`held_cursor_point`, which reads the
    /// hold).
    #[test]
    fn holding_writes_the_devices_point_minus_one() {
        use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
        let mut held = false;
        assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
        platform(false, false).hold_cursor(&mut held);
        assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
        assert_eq!(held_cursor_point(held, Some((3, 4))), NO_CURSOR_POINT);
        assert_eq!(NO_CURSOR_POINT, (-1, -1));
    }

    /// A clip the platform makes while the hold lasts (`ClipCursorToWindow` 0x00413900, +0x5E set at 0x0041395B) is not
    /// applied over the hold's 1 x 1 clip, only marked (+0x5D) for the release.
    #[test]
    fn the_platforms_clip_does_not_replace_the_holds() {
        let mut p = platform(true, false);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert_eq!(p.pump_cursor(held), None);
        assert!(p.clipped);
        assert!(!p.hold_cursor(&mut held));
    }

    /// `ReleaseCursor` 0x00414700 with +0x5E clear jumps to the end (0x00414703-0x00414707): no clip, no ShowCursor,
    /// nothing written, whatever the platform's clip.
    #[test]
    fn releasing_a_cursor_not_held_does_nothing() {
        for clipped in [false, true] {
            let p = platform(true, clipped);
            let mut held = false;
            assert_eq!(p.release_cursor(&mut held), None);
            assert!(!held);
            assert_eq!(p, platform(true, clipped));
        }
    }

    /// Held, the platform's clip set (+0x5D): `ClipCursor(+0x34)`, the client area kept for the hold (0x0041470F).
    #[test]
    fn releasing_with_the_platforms_clip_gives_back_the_client_area() {
        for full_screen in [false, true] {
            let mut held = true;
            assert_eq!(
                platform(full_screen, true).release_cursor(&mut held),
                Some(CursorClip::Confined)
            );
        }
    }

    /// Held, no platform clip (+0x5D clear): `ClipCursor(NULL)` (0x00414715).
    #[test]
    fn releasing_without_the_platforms_clip_frees_the_cursor() {
        for full_screen in [false, true] {
            let mut held = true;
            assert_eq!(
                platform(full_screen, false).release_cursor(&mut held),
                Some(CursorClip::None)
            );
        }
    }

    /// Held: `ShowCursor(TRUE)` (0x00414737), which the rule asks for by returning a clip, whichever clip it is.
    #[test]
    fn releasing_a_held_cursor_shows_it() {
        for clipped in [false, true] {
            let mut held = true;
            assert!(platform(false, clipped).release_cursor(&mut held).is_some());
        }
    }

    /// Held: +0x5E cleared (0x0041473F); the platform's own clip mark (+0x5D) is not touched, and a second release does
    /// nothing.
    #[test]
    fn releasing_clears_the_hold() {
        let p = platform(true, true);
        let mut held = true;
        p.release_cursor(&mut held);
        assert!(!held);
        assert!(p.clipped);
        assert_eq!(p.release_cursor(&mut held), None);
    }

    /// Held: `SetHeldCursorPoint(+0x94)` (0x0041471D-0x00414732): the device's point is the client's again, no longer
    /// -1, -1 (`held_cursor_point`, which reads the hold).
    #[test]
    fn releasing_gives_the_device_the_client_point_again() {
        use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
        let mut held = true;
        assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
        platform(false, false).release_cursor(&mut held);
        assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
    }

    /// A clip `ClipCursorToWindow` made while held (kept at +0x34, marked +0x5D) is the one the release gives back.
    #[test]
    fn a_clip_made_while_held_is_given_back_by_the_release() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        let mut held = true;
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::Confined));
    }

    /// A clip `UnclipCursor` (0x004139A0) let go of while held (+0x5D cleared at 0x004139B7, no `ClipCursor`) is not
    /// given back: the release reads the mark, not the rect kept at +0x34, and frees the cursor (0x00414715).
    #[test]
    fn a_clip_let_go_while_held_is_not_given_back_by_the_release() {
        let mut p = platform(false, true);
        let mut held = true;
        assert_eq!(p.pump_cursor(held), None);
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
        assert!(!held);
    }

    /// WM_MOVE, WM_SIZE and WM_SETFOCUS on a full-screen platform: vtable +0x2C (0x00414B70-0x00414B81), the cursor
    /// confined to the window and the clip marked; held, the clip marked but not applied.
    #[test]
    fn move_size_and_set_focus_clip_the_cursor_when_full_screen() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            let mut p = platform(true, false);
            let mut held = false;
            assert_eq!(
                p.on_window_message(message, &mut held),
                Some(CursorClip::Confined),
                "{message:?}"
            );
            assert!(p.clipped, "{message:?}");
            let mut p = platform(true, false);
            let mut held = true;
            assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
            assert!(p.clipped && held, "{message:?}");
        }
    }

    /// The same messages on a windowed platform: 0x00414B74 returns at once, nothing clipped or let go.
    #[test]
    fn move_size_and_set_focus_do_nothing_when_windowed() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            for clipped in [false, true] {
                let mut p = platform(false, clipped);
                let mut held = false;
                assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
                assert_eq!(p, platform(false, clipped), "{message:?}");
            }
        }
    }

    /// WM_ACTIVATE to active: full screen, vtable +0x2C (0x00414A5D); windowed, nothing (0x00414A54).
    #[test]
    fn activation_clips_the_cursor_only_when_full_screen() {
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(true), &mut held),
            Some(CursorClip::Confined)
        );
        assert!(p.clipped);
        let mut p = platform(false, false);
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(!p.clipped);
        // Activation never ends a hold.
        let mut p = platform(true, false);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(held && p.clipped);
    }

    /// WM_ACTIVATE to inactive: ReleaseCursor (+0x38, 0x00414A1D) ends the hold, then UnclipCursor (+0x30, 0x00414A26),
    /// the hold gone, lets go of the platform's clip: the cursor free and both marks cleared.
    #[test]
    fn deactivation_ends_the_hold_then_lets_go_of_the_clip() {
        for (full_screen, clipped) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut p = platform(full_screen, clipped);
            let mut held = true;
            assert_eq!(
                p.on_window_message(WindowMessage::Activate(false), &mut held),
                Some(CursorClip::None)
            );
            assert!(!held && !p.clipped);
            assert_eq!(p.full_screen, full_screen, "the option is not touched");
        }
        // Not held but clipped: the clip alone let go.
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(false), &mut held),
            Some(CursorClip::None)
        );
        assert!(!p.clipped);
    }

    /// WM_ACTIVATE to inactive with nothing held and nothing clipped: ReleaseCursor's +0x5E test (0x00414703) and
    /// UnclipCursor's +0x5D test both do nothing, so the grab is left as it is.
    #[test]
    fn deactivation_with_nothing_held_or_clipped_leaves_the_cursor_alone() {
        for full_screen in [false, true] {
            let mut p = platform(full_screen, false);
            let mut held = false;
            assert_eq!(p.on_window_message(WindowMessage::Activate(false), &mut held), None);
            assert_eq!(p, platform(full_screen, false));
        }
    }

    /// WM_KILLFOCUS: +0x30 alone (0x00414B8A): the clip mark cleared, the clip let go unless held, the hold kept.
    #[test]
    fn kill_focus_lets_go_of_the_clip_but_not_the_hold() {
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::KillFocus, &mut held),
            Some(CursorClip::None)
        );
        assert!(!p.clipped);
        let mut p = platform(true, true);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
        assert!(held && !p.clipped);
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
    }

    /// A deactivation does not stop the frame's clip: on full screen, the next `PumpMessages` (0x004147B0) clips again.
    #[test]
    fn the_next_full_screen_frame_clips_again_after_a_deactivation() {
        let mut p = platform(true, true);
        let mut held = true;
        p.on_window_message(WindowMessage::Activate(false), &mut held);
        p.on_window_message(WindowMessage::KillFocus, &mut held);
        assert!(!p.clipped);
        assert_eq!(p.pump_cursor(held), Some(CursorClip::Confined));
        assert!(p.clipped);
    }

    /// 0x0086A548: windowed, the factor is 1.0 however the display would stretch.
    #[test]
    fn a_windowed_game_has_no_pixel_aspect() {
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), false, false), 1.0);
    }

    /// 0x0086A52B: `DisableAspectRatioCorrection` set, the factor is 1.0 even fullscreen on a stretching display.
    #[test]
    fn disabling_the_correction_gives_no_pixel_aspect() {
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), true, true), 1.0);
    }

    /// 0x0086A579-0x0086A593: no display mode (the enumeration failing or lacking its sizes) leaves the factor 1.0.
    #[test]
    fn no_display_mode_gives_no_pixel_aspect() {
        assert_eq!(pixel_aspect((0, 0), (1024, 768), true, false), 1.0);
    }

    /// 0x0086A613-0x0086A6BB: fullscreen, (display w / back w) / (display h / back h), in floats. A display taller than
    /// wide is divided the same way: the inverted quotient at 0x0086A5C0 is never taken on the primary display.
    #[test]
    fn the_pixel_aspect_is_the_displays_over_the_back_buffers() {
        let stretched = pixel_aspect((1920, 1080), (1024, 768), true, false);
        assert_eq!(stretched, (1920.0_f32 / 1024.0) / (1080.0_f32 / 768.0));
        assert!((stretched - (16.0 / 9.0) / (4.0 / 3.0)).abs() < 1e-4);
        let upright = pixel_aspect((1080, 1920), (768, 1024), true, false);
        assert_eq!(upright, (1080.0_f32 / 768.0) / (1920.0_f32 / 1024.0));
    }

    /// 0x0086A6E3: a ratio at most [`PIXEL_ASPECT_BAND`] from 1 gives 1.0, on either side of 1 and at the native mode.
    #[test]
    fn a_ratio_within_the_band_gives_no_pixel_aspect() {
        // 1280x1024 (1.25) against 1200x1000 (1.2): 1.0417, within the band.
        assert_eq!(pixel_aspect((1280, 1024), (1200, 1000), true, false), 1.0);
        // 0.96 below 1, within the band too.
        assert_eq!(pixel_aspect((960, 1000), (1000, 1000), true, false), 1.0);
        // The native mode: no stretch.
        assert_eq!(pixel_aspect((1920, 1080), (1920, 1080), true, false), 1.0);
    }

    /// 0x0086A6DB: the band is the double 0.05 (0x00AF70B0), the ratio kept only strictly over it: a ratio of 0.95 as a float
    /// is 0.0500000119 from 1, a hair over, and is kept.
    #[test]
    fn the_band_is_the_double_at_0x00af70b0_kept_only_strictly_over() {
        assert_eq!(PIXEL_ASPECT_BAND, 0.05);
        assert!(f64::from(1.0 - 0.95_f32) > PIXEL_ASPECT_BAND);
        assert_eq!(pixel_aspect((950, 1000), (1000, 1000), true, false), 0.95);
        // 0.951 is under it.
        assert_eq!(pixel_aspect((951, 1000), (1000, 1000), true, false), 1.0);
    }

    /// 0x0086A6C7: ratios on either side of 1 are kept alike once out of the band.
    #[test]
    fn ratios_below_and_above_one_are_both_kept() {
        assert_eq!(pixel_aspect((1000, 1000), (1000, 1250), true, false), 1.25);
        assert_eq!(pixel_aspect((1000, 1250), (1000, 1000), true, false), 0.8);
    }

    /// A camera at the eased zoom `zoom`, its field of view set by `UpdateFieldOfView` (0x0076F120).
    fn fov_at(zoom: f32) -> f32 {
        let mut cam = Camera {
            zoom,
            fov: -1.0,
            ..Camera::default()
        };
        cam.update_field_of_view();
        cam.fov
    }

    /// 0x0076F137..0x0076F157: at or above `s_closeViewZoom` (0x00C0DFFC) of the eased zoom, the close field of view
    /// (0x00C0E000), the threshold itself included (C3 alone, odd parity, no jump).
    #[test]
    fn update_field_of_view_0x0076f120_is_the_close_one_from_the_close_view_zoom() {
        for zoom in [CLOSE_VIEW_ZOOM, 0.75, 1.0] {
            assert_eq!(fov_at(zoom), FOV_CLOSE, "zoom {zoom}");
        }
    }

    /// 0x0076F163..0x0076F194: under the close view's zoom, (1 - t) x 60 + 42.5 x t with t `GetViewBlend(true)`, worked
    /// wide and rounded once to a float. At zoom 0, t = 1 - 1 / 1.5 = 1/3.
    #[test]
    fn update_field_of_view_0x0076f120_blends_close_to_tactical_by_the_view_blend() {
        for zoom in [0.0, -0.5, 0.25, 0.49] {
            let t = f64::from(get_view_blend(zoom));
            let want = ((1.0 - t) * f64::from(FOV_CLOSE) + f64::from(FOV_TACTICAL) * t) as f32;
            assert_eq!(fov_at(zoom), want, "zoom {zoom}");
        }
        assert!(
            (fov_at(0.0) - (60.0 * 2.0 / 3.0 + 42.5 / 3.0)).abs() < 1e-4,
            "{}",
            fov_at(0.0)
        );
        // At zoom -0.25, t = 1 - 0.75 / 1.5 = 1/2: the mean of the two.
        assert!((fov_at(-0.25) - 51.25).abs() < 1e-4, "{}", fov_at(-0.25));
    }

    /// At the tactical end (-1, t = 1) the tactical field of view (0x00C0E004); just under the close view's zoom, all but
    /// the close one: no jump at the threshold.
    #[test]
    fn update_field_of_view_0x0076f120_ends_at_the_tactical_one_and_meets_the_close_one() {
        assert_eq!(fov_at(-1.0), FOV_TACTICAL);
        let under = fov_at(CLOSE_VIEW_ZOOM - 1e-4);
        assert!(under < FOV_CLOSE && FOV_CLOSE - under < 0.01, "{under}");
        // Down the band it only falls.
        let fovs: Vec<f32> = [0.4, 0.0, -0.5, -1.0].iter().map(|&z| fov_at(z)).collect();
        assert!(fovs.windows(2).all(|w| w[1] < w[0]), "{fovs:?}");
    }

    /// 0x0076F13E: a NaN zoom compares unordered (C3, C2 and C0, even parity), so the blend is taken; `GetViewBlend` gives 0
    /// for it (0x0076EB3E), so the field of view is the close one.
    #[test]
    fn update_field_of_view_0x0076f120_a_nan_zoom_is_the_close_one() {
        assert_eq!(fov_at(f32::NAN), FOV_CLOSE);
    }

    /// 0x0076F157 and 0x0076F19F: `SetFOV` with 0 seconds, so the field of view follows the zoom at once, with no lag: each
    /// call is the zoom's own value, whatever the field of view was.
    #[test]
    fn update_field_of_view_0x0076f120_sets_at_once() {
        let mut cam = Camera {
            zoom: -1.0,
            ..Camera::default()
        };
        cam.update_field_of_view();
        assert_eq!(cam.fov, FOV_TACTICAL);
        cam.zoom = 1.0;
        cam.update_field_of_view();
        assert_eq!(cam.fov, FOV_CLOSE);
        cam.zoom = -1.0;
        cam.update_field_of_view();
        assert_eq!(cam.fov, FOV_TACTICAL);
    }

    /// `UpdateViewSwitch` (0x0076FCC9) calls it before the rig eases the zoom this frame: the frame's field of view is the
    /// zoom's from before the ease.
    #[test]
    fn update_field_of_view_0x0076f120_reads_the_zoom_before_the_frames_ease() {
        let mut cam = Camera {
            zoom: 0.0,
            setting: 1.0,
            ..Camera::default()
        };
        cam.zoom_frame(NO_INPUT, None, 0.1);
        assert!(cam.zoom > 0.0, "the zoom eased, {}", cam.zoom);
        assert_eq!(cam.fov, fov_at(0.0));
        assert_ne!(cam.fov, fov_at(cam.zoom));
    }
}

/// The scene camera's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds
/// and cites the instruction that sets it.
#[cfg(test)]
mod camera_tests {
    use crate::camera::camera_rig::{LOOK_AT, LOOK_AT_KEY, Rig, sine_ease_lookup};
    use crate::camera::{CameraShake, MANAGER_STEP, SUBSTEP, ease_zoom, lag, substeps};
    use crate::math::Quat;
    use crate::math::Vec2;
    use crate::math::Vec3;

    fn blend(ease: u32, dt: f32) -> f32 {
        let mut rig = Rig::default();
        rig.place = [0.0, 0.0, 0.0, 0.0];
        rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, ease);
        rig.update_blends(dt);
        rig.place[0]
    }

    /// CameraRig::UpdatePositionBlend 0x006C2580, 0x006C2663: `Vector3::Lerp` is (1 - t) a + t b in floats, not a + (b - a) t.
    #[test]
    fn camera_rig_update_position_blend_0x006c2580_lerps_as_vector3_lerp() {
        let mut rig = Rig::default();
        rig.place = [-19.5, 0.0, 0.0, 0.0];
        rig.set_position([-19.75, 0.0, 0.0, 0.0], 1.0, 0);
        // One substep (under 0.015 s), the progress 0.0125 / 1 in floats.
        rig.update_blends(0.0125);
        let t = 0.0125_f32 / 1.0;
        assert_eq!(rig.place[0], (1.0 - t) * -19.5 + t * -19.75);
        assert_eq!(rig.place[0], -19.503_126);
    }

    /// CameraRig::UpdatePositionBlend 0x006C2580: the ease kind (+0x90) is 1 the sine table at 0x006C25E3, 2 the mean of it and the
    /// progress at 0x006C25E8, 3 the second half of it stretched at 0x006C25ED (the jump past it is the linear), and the progress
    /// advances only for kinds below 4 (0x006C2599).
    #[test]
    fn camera_rig_update_position_blend_0x006c2580_eases_by_kind() {
        let t = 0.01_f32;
        assert_eq!(blend(0, t), t);
        assert_eq!(blend(1, t), sine_ease_lookup(t));
        assert_eq!(blend(2, t), t * 0.5 + sine_ease_lookup(t) * 0.5);
        let s = sine_ease_lookup(t * 0.5 + 0.5);
        assert_eq!(blend(3, t), (s - 0.5) + (s - 0.5));
        // A kind of 4 or more never advances: the blend stays at its start.
        assert_eq!(blend(4, t), 0.0);
    }

    /// CameraRig::UpdatePositionBlend 0x006C25BD: from a progress of 1 the target is the place and the record is over.
    #[test]
    fn camera_rig_update_position_blend_0x006c2580_ends_on_the_target() {
        let mut rig = Rig::default();
        rig.set_position([3.0, 4.0, 5.0, 0.0], 0.1, 0);
        for _ in 0..3 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [3.0, 4.0, 5.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    fn z_turn(degrees: f32) -> Quat {
        Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
    }

    fn near(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 0.999_999
    }

    /// CameraRig::UpdateLookAt 0x006C3010, 0x006C309E: the rig turns to the object's place plus the record's offset, seen from the
    /// blended place (yaw the bearing atan2(-x, y), pitch the elevation, no roll), the record staying (it never finishes).
    #[test]
    fn camera_rig_update_look_at_0x006c3010_turns_the_rig_to_the_object() {
        let mut rig = Rig::default();
        rig.place = [0.0, 0.0, 0.0, 0.0];
        rig.start_look_at(5, [0.0; 4], None);
        // The object at -x is 90 degrees about z; at +z, pitched 90 degrees.
        rig.update(0.01, &|id| (id == 5).then_some([-10.0, 0.0, 0.0, 0.0]));
        assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
        rig.update(0.01, &|id| (id == 5).then_some([0.0, 0.0, 10.0, 0.0]));
        assert!(
            near(rig.orientation, Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)),
            "{:?}",
            rig.orientation
        );
        assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        // The offset is added to the object's place.
        rig.start_look_at(5, [-10.0, 0.0, -10.0, 0.0], None);
        rig.update(0.01, &|id| (id == 5).then_some([0.0, 0.0, 10.0, 0.0]));
        assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
    }

    /// CameraRig::UpdateLookAt 0x006C302E: with no object found the record's own focus stands in for its place; the (1, 0, 0) of `normalized`
    /// for an aim of no length turns the rig to -90 degrees.
    #[test]
    fn camera_rig_update_look_at_0x006c3010_without_an_object_uses_the_focus() {
        let mut rig = Rig::default();
        rig.place = [0.0, 0.0, 0.0, 0.0];
        rig.start_look_at(5, [0.0; 4], Some([0.0, -10.0, 0.0, 0.0]));
        rig.update_blends(0.01);
        assert!(near(rig.orientation, z_turn(180.0)), "{:?}", rig.orientation);
        rig.start_look_at(5, [0.0; 4], Some([0.0; 4]));
        rig.update_blends(0.01);
        assert!(near(rig.orientation, z_turn(-90.0)), "{:?}", rig.orientation);
    }

    /// CameraRig::UpdateLookAt 0x006C3048..0x006C3054: the aim is taken from the rig's blended place (+0x80) as this substep's
    /// position blend left it, not from the place the frame began at: a blend that ends past the focus turns the rig back.
    #[test]
    fn camera_rig_update_look_at_0x006c3010_aims_from_the_blended_place() {
        let mut rig = Rig::default();
        rig.place = [0.0; 4];
        rig.set_position([20.0, 0.0, 0.0, 0.0], 0.01, 0);
        rig.start_look_at(u32::MAX, [0.0; 4], Some([10.0, 0.0, 0.0, 0.0]));
        rig.update_blends(0.01);
        // From (20, 0, 0) the focus is at -x, bearing 90; from the origin it would be at +x, bearing -90.
        assert_eq!(rig.blended, [20.0, 0.0, 0.0, 0.0]);
        assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4CB2: a frame of dt is 1 + trunc(dt / 0.015) substeps, so a whole multiple of 0.015 has a
    /// last one of no length (the float 0.15 is a little over the double 0.15: 11 substeps, the last of 6e-9 s).
    #[test]
    fn camera_rig_update_0x006c4c60_substep_count_is_one_plus_the_truncated_quotient() {
        assert_eq!(substeps(0.0).count(), 1);
        assert_eq!(substeps(0.01).count(), 1);
        assert_eq!(substeps(0.02).count(), 2);
        assert_eq!(substeps(MANAGER_STEP).count(), 11);
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4CDB: each substep is 0.015 while that much is left, and the remainder after.
    #[test]
    fn camera_rig_update_0x006c4c60_substeps_are_fifteen_milliseconds_then_the_remainder() {
        let steps: Vec<f32> = substeps(0.02).collect();
        assert_eq!(steps[0], SUBSTEP);
        assert!((steps[1] - 0.005).abs() < 1e-6, "{steps:?}");
        let last = substeps(MANAGER_STEP).last().unwrap();
        assert!(last.abs() < 1e-6, "{last}");
    }

    /// CameraRig::Update 0x006C4C60: the orbit's lag takes the same substeps, v += (60 rate - 20 v) h then the angle by v h, so at
    /// dt = 0.02 it is 0.015 then 0.005, not 0.01 twice.
    #[test]
    fn camera_rig_update_0x006c4c60_the_orbit_lag_runs_in_the_substeps() {
        let mut speed = 0.0;
        let moved = lag(&mut speed, 1.0, 0.02);
        let (mut v, mut m) = (0.0_f32, 0.0_f32);
        for h in [SUBSTEP, 0.005] {
            v += (60.0 * 1.0 - 20.0 * v) * h;
            m += v * h;
        }
        assert!(
            (speed - v).abs() < 1e-6 && (moved - m).abs() < 1e-7,
            "{speed} {v} {moved} {m}"
        );
    }

    /// CameraRig::Update 0x006C4C60: the zoom's ease takes the same substeps and ends on the goal.
    #[test]
    fn camera_rig_update_0x006c4c60_the_zoom_ease_runs_in_the_substeps() {
        let (mut zoom, mut speed) = (0.0_f32, 0.0_f32);
        ease_zoom(&mut zoom, &mut speed, 1.0, 0.02);
        let (mut z, mut v) = (0.0_f32, 0.0_f32);
        for h in [SUBSTEP, 0.005] {
            let d = (1.0 - z) / 2.0;
            v = (v + 20.0 * d * h).min(2.0);
            z += (v * h).min(d) * 2.0;
        }
        assert!(
            (zoom - z).abs() < 1e-6 && (speed - v).abs() < 1e-6,
            "{zoom} {z} {speed} {v}"
        );
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4C80, 0x006C4C82, 0x006C4E90: the shake is stepped last with the frame's time capped at
    /// 0.15 s (a longer step is the cap, a shorter one is kept): a frame of 5 s moves it no further than one of 0.15 s.
    #[test]
    fn camera_rig_update_0x006c4c60_the_shake_is_stepped_with_the_capped_time() {
        let run = |dt: f32| {
            let mut shake = CameraShake::default();
            assert!(shake.start([3.0, 2.0], [1.0, 1.0], 1.0));
            shake.update(dt);
            shake.update(dt);
            shake.offset()
        };
        assert_eq!(run(5.0), run(MANAGER_STEP));
        assert_ne!(run(0.05), run(MANAGER_STEP));
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4CB6, 0x006C4CF4, 0x006C4D04, 0x006C4D0C, 0x006C4D18, 0x006C4D37, 0x006C4D39: a frame
    /// with no records, or whose records are of a kind with no updater (above 5), runs its substeps and changes nothing; the kinds
    /// with one (0 the position blend, 1 the rotation blend, 3 the look-at, 5 the scalar blend) are each run on their record.
    #[test]
    fn camera_rig_update_0x006c4c60_dispatches_each_record_by_its_kind() {
        let mut rig = Rig::default();
        rig.update_blends(0.0);
        assert!(rig.behaviours().is_empty());
        // A kind with no updater stays and does nothing.
        rig.add_behaviour(6, 9);
        rig.update_blends(0.1);
        assert_eq!(rig.behaviours().len(), 1);
        rig.release_all_behaviours();
        rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, 0);
        rig.set_orientation(z_turn(90.0), 1.0, true);
        rig.set_fov(30.0, 1.0, 0);
        rig.start_look_at(5, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
        assert_eq!(rig.behaviours().len(), 4);
        rig.update_blends(0.1);
        assert!(rig.place[0] > 0.0 && rig.fov > 0.0 && rig.fov < 30.0);
        assert!(!near(rig.orientation, Quat::IDENTITY));
        assert!(rig.is_position_blending());
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4DB3, 0x006C4DF1: a record whose updater answers true is removed and the substeps go on
    /// over the rest: a blend that ends in the frame's first substep is gone, and the others still ran every substep.
    #[test]
    fn camera_rig_update_0x006c4c60_removes_a_finished_record_and_goes_on() {
        let mut rig = Rig::default();
        rig.set_position([1.0, 0.0, 0.0, 0.0], 0.001, 0);
        rig.set_fov(30.0, 1.0, 0);
        rig.update_blends(0.1);
        assert!(!rig.is_position_blending());
        assert_eq!(rig.place[0], 1.0);
        // The field of view's blend ran all seven substeps, which sum to 0.1 s: a tenth of the way.
        assert!((rig.fov - 3.0).abs() < 1e-4, "{}", rig.fov);
    }

    /// CameraRig::Update 0x006C4C60, 0x006C4E02, 0x006C4E09: the collision modes (1 the pull-in, 3 the tactical test) are the explore
    /// camera's (camera.rs, `Camera::pull_in`), which this rig does not run; with neither the final place is the blended place.
    #[test]
    fn camera_rig_update_0x006c4c60_the_final_place_is_the_blended_place_without_a_pull() {
        let mut rig = Rig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 1.0, 0);
        rig.update_blends(0.05);
        assert_eq!(rig.place, rig.blended);
    }

    /// CameraRig::UpdateLookAt 0x006C3010, 0x006C3027, 0x006C302E: the look-at finds its object in the world as `FindObject` 0x006C2850
    /// does (an object, not an area or the module) and aims at its place; an id the world has no object for aims at the focus.
    #[test]
    fn camera_rig_update_look_at_0x006c3010_aims_at_an_object_of_the_world() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "", 0, Vec3::ZERO);
        let object = world.add(ObjectType::Placeable, "plc", "plc_x", area, Vec3::new(-10.0, 0.0, 0.0));
        let mut rig = Rig::default();
        rig.start_look_at(object, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
        rig.update_in_world(0.01, &world);
        assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
        // An area is not an object: the focus (+y, bearing 0) is aimed at.
        rig.start_look_at(area, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
        rig.update_in_world(0.01, &world);
        assert!(near(rig.orientation, z_turn(0.0)), "{:?}", rig.orientation);
    }

    /// A scene that records what the pull-in sweeps and answers no hit.
    struct Recorder(std::cell::RefCell<Vec<(f32, u32)>>);

    impl crate::camera::Sweeps for Recorder {
        fn camera_sweep(&self, _: Vec3, _: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
            self.0.borrow_mut().push((radius, mask));
            None
        }
        fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    /// 0x006C3710: the pull-in sweeps a capsule of radius 0.25 under mask 0x1024 (placeables, statics, trees); no hit skips the
    /// pull (0x006C377B), so the camera stays at the orbit's place, as in a level whose scene holds no placeable in the way. With
    /// no scene at all the camera is likewise left at the orbit's place: nothing else (walk grid, terrain) is swept.
    #[test]
    fn camera_rig_pull_in_0x006c3710_sweeps_0x1024_and_no_hit_leaves_the_orbit_place() {
        use crate::camera::Camera;
        let (pivot, raw) = (Vec3::new(0.0, 0.0, 1.8), Vec3::new(0.0, 3.0, 1.8));
        let mut camera = Camera {
            zoom: 1.0,
            ..Camera::default()
        };
        let scene = Recorder(Default::default());
        assert_eq!(camera.pull_in(Some(&scene), raw, pivot, 1.0 / 30.0), raw);
        assert_eq!(scene.0.borrow().first(), Some(&(0.25, 0x1024)));
        assert_eq!(camera.pull_in(None, raw, pivot, 1.0 / 30.0), raw);
    }

    /// CameraControllerExplore::PartyInView 0x00770230: each creature (the controlled one and every member) is pushed along the way
    /// from the trial focus to the last by its own radius, vslot 0x9C (`CCCreature::PersonalSpace` 0x006A21A0, PerSpace) plus the
    /// margin (0x00770294, 0x00770310 call the slot per creature), so a wide creature is pushed off the screen and a narrow one not.
    #[test]
    fn camera_controller_explore_party_in_view_0x00770230_pushes_each_by_its_own_personal_space() {
        use crate::camera::{AREA_NEAR, FAR_RADIUS, FOV_TACTICAL, TACTICAL_HEIGHT, TACTICAL_PITCH, View};
        /// Fixture: a place far off the screen, for the controlled creature.
        const OFF_SCREEN: Vec3 = Vec3::new(0.0, -500.0, 0.0);
        /// Fixture: the window's size.
        const WINDOW: [f32; 2] = [1600.0, 900.0];
        /// Fixture: a narrow creature's PerSpace.
        const NARROW: f32 = 0.35;
        /// Fixture: a creature wide enough to be pushed off any screen.
        const WIDE: f32 = 1000.0;
        /// Fixture: the last focus, one metre from the trial.
        const LAST: Vec2 = Vec2::new(0.0, 1.0);
        let view = |space: f32| View {
            // The controlled creature far off the screen, so that only the member can be seen.
            at: OFF_SCREEN,
            height: TACTICAL_HEIGHT,
            radius: FAR_RADIUS,
            pitch: TACTICAL_PITCH.to_radians(),
            yaw: 0.0,
            fov: FOV_TACTICAL.to_radians(),
            near: AREA_NEAR,
            size: WINDOW,
            focus_z: 0.0,
            space,
        };
        let member = [(Vec3::ZERO, false)];
        let seen = |space: f32| view(NARROW).party_in_view(LAST, Some(Vec2::ZERO), &member, &[space]);
        assert!(seen(NARROW));
        assert!(!seen(WIDE));
    }

    /// CameraControllerExplore::ResetBehind 0x00770FF0 (with `OnTargetChanged` 0x007709B0 for a first creature): neither writes the
    /// focus ease's flag +0x188 or the height ramp's +0x1AC, so an ease that runs goes on through a reset.
    #[test]
    fn camera_controller_explore_reset_behind_0x00770ff0_leaves_a_running_ease() {
        use crate::camera::Camera;
        /// Fixture: a focus ease under way (from, time done, length).
        const EASE: (Vec3, f32, f32) = (Vec3::new(1.0, 2.0, 3.0), 0.1, 0.5);
        /// Fixture: a height ramp under way (from, time done, length).
        const RAMP: (f32, f32, f32) = (1.8, 0.1, 0.5);
        /// Fixture: the creature's height.
        const TALL: f32 = 1.75;
        let mut camera = Camera {
            easing: Some(EASE),
            height_ramp: Some(RAMP),
            ..Camera::default()
        };
        camera.target_entered(0.0, TALL, &[]);
        assert_eq!(camera.easing, Some(EASE));
        assert_eq!(camera.height_ramp, Some(RAMP));
    }

    /// `GetFocus` (0x0076EC30) hands on the stored focus whole, the three lanes +0x70, +0x74 and +0x78 (0x0076EC34 to
    /// 0x0076EC42): the tactical view's test, which takes the focus through it, puts its sphere about that very point, no
    /// lane flattened or swapped.
    #[test]
    fn get_focus_0x0076ec30_hands_on_all_three_lanes_as_stored() {
        use crate::camera::{Camera, Sweeps};
        /// Fixture: how near the focus read back is to the one stored, metres.
        const EPSILON: f32 = 1e-4;
        /// Fixture: a focus with three different lanes.
        const FOCUS: Vec3 = Vec3::new(3.0, -7.0, 11.0);
        /// Records where the sphere was asked.
        #[derive(Default)]
        struct Asked(std::cell::Cell<Option<Vec3>>);
        impl Sweeps for Asked {
            fn camera_sweep(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Option<Vec3> {
                None
            }
            fn ray_clear(&self, _: Vec3, _: Vec3, _: u32) -> bool {
                true
            }
            fn sphere_clear(&self, at: Vec3, _: f32, _: u32) -> bool {
                self.0.set(Some(at));
                true
            }
        }
        let cam = Camera {
            focus: Some(FOCUS),
            ..Camera::default()
        };
        let scene = Asked::default();
        assert!(cam.tactical_view_clear(Some(&scene), false));
        // The sphere's place less the orbit's arm and the pivot's height is the focus the getter handed over.
        let read =
            scene.0.get().unwrap() - cam.get_orbit_place(Vec3::ZERO) - Vec3::new(0.0, 0.0, cam.get_pivot_offset());
        assert!((read - FOCUS).length() < EPSILON, "{read:?}");
    }

    /// `GetFocus` (0x0076EC30) stores only to its caller's out (0x0076EC37, 0x0076EC3C, 0x0076EC42): the controller's
    /// focus is as it was after its readers, the tactical view's test and the switch of the controlled creature (which
    /// makes the pan of it), have read it.
    #[test]
    fn get_focus_0x0076ec30_leaves_the_focus_as_it_was() {
        use crate::camera::Camera;
        /// Fixture: a focus with three different lanes, and the newly controlled creature's place.
        const FOCUS: Vec3 = Vec3::new(3.0, -7.0, 11.0);
        const LIVE: Vec3 = Vec3::new(1.0, 2.0, 5.0);
        let mut cam = Camera {
            focus: Some(FOCUS),
            tactical_view: true,
            ..Camera::default()
        };
        assert!(cam.tactical_view_clear(None, true));
        cam.target_switched(Vec3::ZERO, LIVE);
        // The pan is the focus read, less the creature's place.
        assert_eq!(cam.pan, Vec2::new(FOCUS.x - LIVE.x, FOCUS.y - LIVE.y));
        assert_eq!(cam.focus, Some(FOCUS));
    }

    /// `GameModeExplore::UpdateCamera` (0x0070B6C0) publishes the controller's focus x and y as the camera's pivot (its
    /// `GetFocus`, vtable +0x30, at 0x0070B779 and 0x0070B7A8), read after the controller's update: the creature's place
    /// with the pan, not the creature's place alone.
    #[test]
    fn update_camera_0x0070b6c0_publishes_the_controllers_focus_as_the_pivot() {
        use crate::camera::Camera;
        let live = Vec3::new(1.0, 2.0, 0.0);
        let mut cam = Camera {
            pan: Vec2::new(3.0, -4.0),
            ..Camera::default()
        };
        let focus = cam.update_focus(live, 1.0 / 60.0);
        assert_eq!((focus.x, focus.y), (4.0, -2.0));
        // What GetFocus hands on afterwards is that very focus.
        let kept = cam.focus.unwrap();
        assert_eq!((kept.x, kept.y), (focus.x, focus.y));
    }

    /// `GameModeExplore::UpdateCamera` (0x0070B6C0) runs the controller's update before the rig's (`CameraRig::Update`
    /// 0x006C4C60 at 0x0070B6FB). So the rig orbits the pivot the controller set this frame, and the camera position it then
    /// publishes (rig +0x70, +0x74) moves with that pivot.
    #[test]
    fn update_camera_0x0070b6c0_the_rig_orbits_this_frames_pivot() {
        use crate::camera::Camera;
        const RADIUS: f32 = 5.0;
        const DT: f32 = 1.0 / 60.0;
        let mut a = Camera::default();
        let mut b = Camera::default();
        let pivot_a = a.update_focus(Vec3::new(0.0, 0.0, 0.0), DT);
        let pivot_b = b.update_focus(Vec3::new(10.0, -6.0, 0.0), DT);
        let eye_a = a.update_orbit(pivot_a, RADIUS, DT);
        let eye_b = b.update_orbit(pivot_b, RADIUS, DT);
        let moved = eye_b - eye_a;
        assert!(
            (moved.x - 10.0).abs() < 1e-4 && (moved.y + 6.0).abs() < 1e-4,
            "{moved:?}"
        );
        let off = eye_a - pivot_a;
        assert!((off.x * off.x + off.y * off.y).sqrt() <= RADIUS + 1e-4);
    }
}
