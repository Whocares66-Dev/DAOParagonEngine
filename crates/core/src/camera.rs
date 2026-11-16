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
    use super::*;
    use std::f32::consts::PI;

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
}
