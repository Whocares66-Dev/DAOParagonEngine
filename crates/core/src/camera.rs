//! The camera (issue #392): one camera for the whole game, as the exe has it. [`CameraRig`] is the camera itself, the
//! one every game mode moves; [`CameraController`] is the player's intent for the explore and combat camera; [`update`] is
//! a frame of those two modes (`GameModeExplore::UpdateCamera` 0x0070B6C0: the controller's update, then the rig's), and
//! [`settle`] the load-time placing behind the creature. Every other mode updates the rig alone
//! (`GameMode::UpdateCamera` 0x006942C0: [`CameraRig::update_around`]) and places it with the rig's setters.
//!
//! Places are the game's (x, y, z, z up), angles radians unless a name says degrees, and nothing here knows an engine, a
//! clock or a window: the host hands a frame's input, the followed creature, the party, the scene's answers and the
//! frame's seconds ([`Frame`]), and takes the rig's place, orientation and field of view. The frame's seconds are the
//! frame clock's, not the world's: the camera runs while the game is paused (`CClientExoApp::FrameUpdate` 0x005D7560).
//!
//! The zoom: the controller's setting z from -1 (tactical) to 1 (close), the rig's zoom s = (z + 1) / 2 eased toward it,
//! the orbit's radius s x 3 + (1 - s) x 20 m. The close view is s from 0.75 up; zooming out past it goes all the way to
//! the tactical view (s = 0), zooming in from there back to s = 0.75. Between, by t = 1 - s / 0.75, the pitch goes to 45
//! degrees, the pivot's height to 1.8 m and the field of view from 60 to 42.5 degrees.

pub mod camera_rig;
#[cfg(test)]
mod contract;
pub mod controller;
pub mod look_latch;
pub mod near_fade;

pub use camera_rig::{Around, CameraRig, CameraShake, CollisionMode, Trail};
pub use controller::{CameraController, Told};

use crate::math::angle::degrees_to_radians;
use crate::math::{Vec2, Vec3};
use std::f32::consts::FRAC_1_SQRT_2;

/// `g_closeDistance` (0x00C0E010) and `g_farDistance` (0x00C0E00C): the orbit's radius at the close and the tactical end,
/// metres, which `CameraControllerExplore::Update` (0x007714B0) writes into the controller every frame.
pub const CLOSE_RADIUS: f32 = 3.0;
pub const FAR_RADIUS: f32 = 20.0;
/// `CameraControllerExplore::s_closeViewZoom` (0x00C0DFFC): the eased zoom (-1 to 1) under which the view is the tactical
/// one (`UpdateViewSwitch` 0x0076FBF0), which is 0.75 on the rig's 0 to 1.
pub const CLOSE_VIEW_ZOOM: f32 = 0.5;
/// `s_tacticalPitchDegrees` (0x00C0E014) and `s_closeViewPitchDegrees` (0x00C0E018): the tactical view's pitch and the
/// pitch the close view resumes at, degrees from straight above.
pub const TACTICAL_PITCH: f32 = 45.0;
pub const RESET_PITCH: f32 = 85.0;
/// `s_tacticalPivotHeight` (0x00C0E028): the pivot's height over the focus at the tactical view.
pub const TACTICAL_HEIGHT: f32 = 1.8;
/// `s_closeFieldOfView` (0x00C0E000) and `s_tacticalFieldOfView` (0x00C0E004): vertical, degrees.
pub const FOV_CLOSE: f32 = 60.0;
pub const FOV_TACTICAL: f32 = 42.5;
/// The area camera's near plane (`SceneCamera` creation, 0x0040AE60, through `SceneCamera::SetNearFar` 0x00537780 and
/// `ICameraInternal::SetNearFar` 0x00465670, read back by `GetNear` 0x00465750).
pub const AREA_NEAR: f32 = 0.15;
/// The half `ICameraInternal::ProjectToScreen` (0x00465BB0, the double at 0x00AE70F8) scales and shifts the projected x
/// and y by into the viewport.
pub const NDC_HALF: f32 = 0.5;
/// The rig's substep (0x00B107E8) and its longest step (0x00C038F4, the float 0x3E199999: one step under 0.15, whose
/// quotient by the substep rounds to 10 in the single precision D3D9 leaves the x87 in, no `D3DCREATE_FPU_PRESERVE`
/// being asked by `D3DGraphicsDriverManager`, so a capped frame is eleven substeps, as [`substeps`] cuts it), seconds.
pub const SUBSTEP: f32 = 0.015;
pub const MANAGER_STEP: f32 = 0.149_999_99;
/// Degrees of view turn per unit of the shake's offset: the double at 0x00B00610 that `FrameUpdate` (0x005D7560)
/// multiplies it by.
pub const SHAKE_DEGREES: f32 = 50.0;
/// The step the load-time sites give the controller's update and the rig's (`GameModeLoading::Enter` 0x006C5950,
/// `BeginFade` 0x006C60F0, `CCArea::ReadFromSave` 0x006882C0) and `ResetBehind` (0x00770FF0) the party's height: the
/// float 65505 at 0x00B07ECC. It ends every ease at once, and the base update tells it from a frame's step by its value.
pub const SETTLE_STEP: f32 = 65505.0;

/// The wheel's step a notch over `MouseZoomSensitivity` (0x00C0E008), and the zoom keys' notches a second over it
/// (0x00B02CD0).
pub const ZOOM_STEP: f32 = 0.05;
pub const ZOOM_KEY_RATE: f32 = 5.0;
/// `UpdatePitch::s_closeViewMinPitchDegrees` (0x00C0E050) and `s_closeViewMaxPitchDegrees` (0x00C0E054): the close view's
/// pitch limits, degrees.
pub const PITCH_MIN: f32 = 30.0;
pub const PITCH_MAX: f32 = 150.0;
/// The orbit's lag (`UpdateOrbit` 0x006C2C20): v += (60 x rate - 20 x v) x h.
const ORBIT_GAIN: f32 = 60.0;
const ORBIT_DAMP: f32 = 20.0;
/// The rig's zoom ease (`UpdateOrbit`): the speed's gain a unit of gap a second (0x00C038D4) and its top (0x00C038D0).
const ZOOM_EASE_GAIN: f32 = 20.0;
const ZOOM_EASE_MAX: f32 = 2.0;
/// A mickey's rate over the sensitivity and the frame's seconds (`ReadInput` 0x007EDC60: 0.04 at 0x00B24560, 0.05 at
/// 0x00AF70B0), and the rate's clamp (0x00B24558).
pub const MICKEY: f32 = 0.04 * 0.05;
pub const ORBIT_RATE_MAX: f32 = 20.0;
/// `ReadInput`'s least step for the mouse and the keys (the 1e-6 at 0x00B24554): at or under it only the analog inputs
/// are read, which are left out.
const MIN_INPUT_STEP: f32 = 1e-6;
/// The turn keys' rate (`ReadInput` 0x007EE26D-0x007EE3F9): at once 0.1, growing 3 a second to 1.
const KEY_TURN_START: f32 = 0.1;
const KEY_TURN_GAIN: f32 = 3.0;
/// The pitch keys' rate (0x00AE7128).
pub const TILT_KEY_RATE: f32 = 0.4;

/// The pull-in capsule's and the clearance sphere's radius (0x3E800000) and their mask (level geometry, placeables,
/// trees); the wide sphere's scale (`CameraRig::IsSphereClear` 0x006C28B0, 10.0 at 0x00C038F0) and the tactical ray's mask
/// (`IsTacticalViewClear` 0x0076F380).
pub const PULL_RADIUS: f32 = 0.25;
pub const PULL_MASK: u32 = 0x1024;
const WIDE_SCALE: f32 = 10.0;
const TACTICAL_RAY_MASK: u32 = 0x20;
/// The pull-in's speed in (0x00C038E4), the release's top speed (0x00C038E0), its gain a second (0x00C038D8) and the
/// band's factor on it (0x00C038DC).
const PULL_IN: f32 = 15.0;
const RELEASE_MAX: f32 = 15.0;
const RELEASE_GAIN: f32 = 10.0;
const RELEASE_BAND: f32 = 30.0;
/// The pull-in's smallness (the float 1e-6 at 0x00B107FC): a squared move, a difference of pulls or a pull under it
/// counts as none.
const PULL_EPSILON: f32 = 1e-6;
/// `ApplyPullInHit`'s back-move test: a move's dot with the look under the float 0.0 at 0x00B190A4 is against it.
const PULL_BACK_DOT: f32 = 0.0;
/// The seconds the close view's resume pitch eases over (`UpdatePitch` 0x0076F1B0, 0x00C0E01C) and the gap, degrees, under
/// which it is put on its goal (0x00B1D930).
const CLOSE_PITCH_EASE: f32 = 0.1;
const CLOSE_PITCH_EPSILON: f32 = 1e-6;

/// How far under the party's highest member its height may be (0.25 x 20 m x cos 45: 0x00C0E00C, 0x00C0E014, 0x00C0E034).
const PARTY_MARGIN: f32 = 0.25 * 20.0 * FRAC_1_SQRT_2;
/// `ScreenEdgePanningPixels` (DebugOptions' default, 0x006F9140).
const EDGE_PIXELS: f32 = 1.0;
/// `s_arrowPanSpeed` (0x00C0E020): the pan keys' and the screen's edge's pan, m/s.
pub const PAN_SPEED: f32 = 20.0;
/// `PartyInView`'s margin past a member's personal space (0x00C0E024), and the least length of the way it lengthens.
const MEMBER_MARGIN: f32 = 0.5;
const MIN_WAY: f32 = 1e-6;
/// The margins `ObjectScreenPosition` (0x0076EBE0) gives `IsObjectOnScreen`: none.
const NO_MARGIN: [f32; 2] = [0.0; 2];
/// `KeepInView`'s margins as fractions of the client: a hostile target's (0x00C0E030) and a selected member's
/// (0x00C0E02C).
const HOSTILE_MARGIN: f32 = 0.33;
const SELECTED_MARGIN: f32 = 0.25;
/// `EaseFocusBackToTarget` (0x0076F470): the distance past which the focus is not eased (0x00B03BF8).
const BACK_FAR: f32 = 60.0;
/// The focus ease's length at no distance (0x00C0E044), its least (0x00C0E048), and the distance past which a change of
/// creature cuts (0x00C0E04C).
const FOCUS_EASE_SECONDS: f32 = 0.6;
const FOCUS_EASE_MIN_SECONDS: f32 = 0.3;
const FOCUS_EASE_MAX_DISTANCE: f32 = 15.0;
/// `PullToParty`'s acceleration (0x00C0E038), its least squared pan (0x00B1D930) and the squared distance its search for
/// the nearest member starts from (0x00B07ECC).
const PARTY_PULL: f32 = 30.0;
const PAN_MIN_SQ: f32 = 1e-6;
const NEAREST_START: f32 = 65505.0;
/// The time the party's height closes its gap over (0x00C0E03C) and the gap it is put on its goal under (0x00B1D930).
const PARTY_EASE: f32 = 0.33;
const PARTY_SNAP: f32 = 1e-6;
/// The time the pivot's height closes its gap to the creature's over (0x00C11C30) and the gap it is put on it under
/// (0x00B24554).
const TARGET_HEIGHT_EASE_SECONDS: f32 = 0.15;
const TARGET_HEIGHT_SNAP: f32 = 1e-6;
/// The three quarters of a turn `TurnBehind` adds to the creature's bearing (the double 270.0 at 0x00B10808): the bearing
/// counts from +y, the yaw from +x, and the camera stands on the far side from the creature's forward.
const BEHIND_TURN_DEGREES: f32 = 270.0;

/// What the physics scene answers the camera.
pub trait Sweeps {
    /// A capsule of `radius` (0.1 m tall) swept from `from` to `to` under `mask`: the first touch, if any
    /// (`World::SweepCapsuleNearest` 0x006490B0).
    fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3>;
    /// Whether the ray from `from` to `to` hits nothing under `mask` (`World::IsRayClear` 0x00648DA0).
    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool;
    /// Whether a sphere of `radius` at `at` meets nothing under `mask` (`World::OverlapSphereNearest` 0x006493E0).
    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool;
}

/// The camera's numbered inputs for a frame (`Input::RegisterActions` 0x006E30D0), as the explore and combat modes'
/// groups give them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Input 14, the look button, and 16, the pan button, held.
    pub look: bool,
    pub pan: bool,
    /// The look latch ([`look_latch::LookLatch`]): the hold has become a drag.
    pub latched: bool,
    /// The mouse's movement this frame, mickeys (inputs 11 and 12, and 17 and 18 for the pan).
    pub mouse: [i32; 2],
    /// The wheel's notches since the last update, in positive (the controller's +0x44: [`wheel_notch`]).
    pub wheel: i32,
    /// Inputs 23 and 24, the zoom keys; 26 and 27, the turn keys; 9 and 10, the pitch keys; 19 to 22, the pan keys.
    pub zoom_in: bool,
    pub zoom_out: bool,
    pub turn_left: bool,
    pub turn_right: bool,
    pub pitch_up: bool,
    pub pitch_down: bool,
    pub pan_up: bool,
    pub pan_down: bool,
    pub pan_left: bool,
    pub pan_right: bool,
    /// Input 43, the cursor's pixel, none where the input has no cursor.
    pub cursor: Option<[i32; 2]>,
    /// The cursor against the client rectangle for the screen's edge: its place and the client's size, pixels.
    pub edge: Option<([f32; 2], [f32; 2])>,
}

/// The client options the camera reads: `MouseSensitivity`, `MouseZoomSensitivity`, `InvertXAxis`, `InvertYAxis` and
/// `ScreenEdgePanning`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub sensitivity: f32,
    pub zoom_sensitivity: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub edge_panning: bool,
}

/// The followed creature this frame: its place (+0x120), its forward (+0x130), its height (slot 108, asked with whether
/// it is on the followed list) and its personal space (slot +0x9C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub place: Vec3,
    pub forward: Vec3,
    pub height: f32,
    pub space: f32,
}

/// A member of the active party (`CollectActivePartyMembers` 0x00770E80): its place, whether the selection holds it, and
/// its personal space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Member {
    pub place: Vec3,
    pub selected: bool,
    pub space: f32,
}

/// Who the tactical view's tests look at: the active party in its order, and the places of `IsHostileTargetInCentre`'s
/// creatures (0x00770A10: the members' attack targets that are active and hostile to the controlled creature).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Party {
    pub members: Vec<Member>,
    pub hostile_targets: Vec<Vec3>,
}

/// What a frame of the explore camera is given.
pub struct Frame<'a> {
    pub input: Input,
    pub options: Options,
    /// The followed creature, none where its id finds no creature.
    pub target: Option<Target>,
    pub party: &'a Party,
    /// The renderer camera's near plane and the client's size, for the tests of what is on the screen.
    pub near: f32,
    pub client: [f32; 2],
    pub around: Around<'a>,
    /// The ground under a pixel: the point of the horizontal plane at a height that the renderer camera's ray through
    /// the pixel meets (its unprojection, slot +0x44).
    pub ground_under: &'a dyn Fn([i32; 2], f32) -> Option<Vec2>,
}

/// A frame of the explore and combat modes' camera (`GameModeExplore::UpdateCamera` 0x0070B6C0, which combat inherits):
/// `CameraControllerExplore::Update` (0x007714B0), then `CameraRig::Update` (0x006C4C60), whose tactical sphere test
/// flags the controller. So the rig eases the zoom and runs the lag after the controller's whole update, on the rates
/// and the records the controller just handed it.
pub fn update(controller: &mut CameraController, rig: &mut CameraRig, frame: &Frame, dt: f32) -> Told {
    let told = controller.update(rig, frame, dt);
    if rig.update_around(dt, &frame.around) {
        controller.flag_blocked();
    }
    told
}

/// The load-time placing (`GameModeLoading::Enter` 0x006C5950 when the mode left was a conversation or a cutscene,
/// `GameModeLoading::BeginFade` 0x006C60F0, `CCArea::ReadFromSave` 0x006882C0), after the host's `SetTarget` of the
/// controlled creature: the reset byte, `SyncZoomToScene`, then both updates once with a step of 65505 s, so the camera
/// is behind the creature before the first frame.
pub fn settle(controller: &mut CameraController, rig: &mut CameraRig, frame: &Frame, room_level: bool) -> Told {
    controller.request_reset();
    controller.sync_zoom_to_scene(rig, room_level, frame.target.as_ref().map(|t| t.place));
    update(controller, rig, frame, SETTLE_STEP)
}

/// `Vector3::FromSpherical` (0x004D4990): the point at `radius` from the origin, `yaw` from +x toward +y and `pitch` from
/// straight above (+z): r (sin p cos y, sin p sin y, cos p). The orbit's place about its pivot.
pub fn from_spherical(radius: f32, yaw: f32, pitch: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    Vec3::new(
        radius * cos_yaw * sin_pitch,
        sin_yaw * radius * sin_pitch,
        radius * cos_pitch,
    )
}

/// `Vector3::ToSpherical` (0x004D4A40): a point's radius, yaw and pitch, the other way from [`from_spherical`]; a point at
/// the origin has a pitch of 0.
pub fn to_spherical(point: Vec3) -> (f32, f32, f32) {
    let radius = point.length();
    let yaw = point.y.atan2(point.x);
    let pitch = if radius > 0.0 {
        (point.z / radius).clamp(-1.0, 1.0).acos()
    } else {
        0.0
    };
    (radius, yaw, pitch)
}

/// The lengths of the substeps `CameraRig::Update` (0x006C4C60) cuts a frame of `dt` seconds (already at most the rig's
/// longest step) into: 1 + trunc(dt / 0.015) of them (0x006C4CB2), each the time left if that is under 0.015, else 0.015,
/// the time left falling by 0.015 after each (0x006C4DE0). On a whole multiple of 0.015 the last one is of no length.
pub fn substeps(dt: f32) -> impl Iterator<Item = f32> {
    let count = 1 - (dt / -SUBSTEP) as i32;
    let mut left = dt;
    (0..count.max(0)).map(move |_| {
        let step = if left < SUBSTEP { left } else { SUBSTEP };
        left -= SUBSTEP;
        step
    })
}

/// `CameraControllerExplore::GetViewBlend(true)` (0x0076EAB0) at the eased zoom `zoom` (-1 to 1): under
/// [`CLOSE_VIEW_ZOOM`], 1 - |zoom - (-1)| / |-1 - 0.5|, so 1 at the tactical view and 0 at the close view's edge; 0 at
/// and above it. Its other way, toward the close view, only scales a sideways term of the focus that is always zero.
pub fn get_view_blend(zoom: f32) -> f32 {
    if zoom < CLOSE_VIEW_ZOOM {
        1.0 - (zoom + 1.0).abs() / (-1.0 - CLOSE_VIEW_ZOOM).abs()
    } else {
        0.0
    }
}

/// A wheel notch's worth of the zoom (`AddWheelZoomIn` 0x007EDB60, `AddWheelZoomOut` 0x007EDB90, from the explore mode's
/// `CameraZoomInMessage` and `CameraZoomOutMessage` handlers 0x0070BD70 and 0x0070BD90): the notch counts only while
/// input 23 (the zoom-in key) is not down, for the out notch too.
pub fn wheel_notch(notch: i32, zoom_in_held: bool) -> i32 {
    if zoom_in_held { 0 } else { notch }
}

/// Where the screen's edge pans (`ReadInput` 0x007EE515-0x007EE5D6, its own test of the cursor against the client
/// rectangle): x -1 within the pixels of the left edge, 1 of the right; y 1 of the top, -1 of the bottom.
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

/// The party's height the tactical view looks at (`EaseTacticalHeight` 0x00770030): max(the highest member's z less
/// [`PARTY_MARGIN`], the members' mean z); none without members.
pub fn party_height(members: &[Member]) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let top = members.iter().map(|m| m.place.z).fold(f32::MIN, f32::max);
    let mean = members.iter().map(|m| m.place.z).sum::<f32>() / members.len() as f32;
    Some((top - PARTY_MARGIN).max(mean))
}

/// `CameraControllerBase::TurnBehind` (0x007EE880): the rig's yaw that puts the camera behind a creature whose forward is
/// `forward`: its bearing (`Vector3::ToAngle` 0x004EE570) plus [`BEHIND_TURN_DEGREES`], wrapped into 0..360
/// (`Angle::Wrap` 0x004EDD70), in radians.
pub fn turn_behind(forward: Vec3) -> f32 {
    let degrees = crate::math::angle::wrap_degrees(forward.to_angle() + BEHIND_TURN_DEGREES, 0.0, 360.0);
    degrees_to_radians(degrees)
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

/// `World::IsObjectOnScreen` (0x007C4D20) for the camera as the rig last placed it, which is the camera last drawn,
/// turned by the shake as `FrameUpdate` (0x005D7560) turned it ([`CameraRig::view_orientation`]): the game's point `p`
/// is at least the near plane away along the view (`ICameraInternal::ProjectToScreen` 0x00465BB0, its clip z at
/// 0x00465C5A) and its pixel, each axis truncated toward zero (`ProjectToScreenInt` 0x00465700), is inside the client
/// less the margins ([`contains_point_with_margin`]).
pub fn on_screen(rig: &CameraRig, frame: &Frame, p: Vec3, margin: [f32; 2]) -> bool {
    let from_eye = p - Vec3::new(rig.place[0], rig.place[1], rig.place[2]);
    let view = rig.view_orientation();
    let (right, forward, up) = (view.x_axis(), view.y_axis(), view.z_axis());
    let (x, y, depth) = (from_eye.dot(right), from_eye.dot(up), from_eye.dot(forward));
    if depth.is_nan() || depth < frame.near {
        return false;
    }
    let half = (degrees_to_radians(rig.fov) / 2.0).tan();
    let aspect = frame.client[0] / frame.client[1].max(1.0);
    // x = (ndc.x x 0.5 + 0.5) x width, y = (0.5 - ndc.y x 0.5) x height (0x00465C8F-0x00465CCB).
    let (ndc_x, ndc_y) = (x / (depth * half * aspect), y / (depth * half));
    let pixel = [
        ((ndc_x * NDC_HALF + NDC_HALF) * frame.client[0]).trunc(),
        ((NDC_HALF - ndc_y * NDC_HALF) * frame.client[1]).trunc(),
    ];
    contains_point_with_margin([0.0; 2], frame.client, pixel, margin)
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

/// What the camera's rule tests share: a frame's inputs held by value ([`fixture::Stage`]) and a scene that answers as
/// told and keeps what it was asked ([`fixture::Scene`]).
#[cfg(test)]
pub(crate) mod fixture {
    use super::*;
    use std::cell::RefCell;

    /// Fixture: the client's size, pixels; the creature's height and personal space; the options' sensitivities (the
    /// game's defaults, `MouseSensitivity` 1 and `MouseZoomSensitivity` 2).
    pub const CLIENT: [f32; 2] = [1280.0, 720.0];
    pub const TALL: f32 = 1.7;
    pub const SPACE: f32 = 0.35;
    pub const SENSITIVITY: f32 = 1.0;
    pub const ZOOM_SENSITIVITY: f32 = 2.0;
    /// Fixture: metres of ground a pixel of [`ground`].
    pub const GROUND_SCALE: f32 = 0.01;

    /// One question the camera asked the scene, with its arguments.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Asked {
        Sweep {
            from: Vec3,
            to: Vec3,
            radius: f32,
            mask: u32,
        },
        Ray {
            from: Vec3,
            to: Vec3,
            mask: u32,
        },
        Sphere {
            at: Vec3,
            radius: f32,
            mask: u32,
        },
    }

    /// A scene that answers as told: every sweep touches at `sweep`, every ray is blocked or clear, and a sphere of at
    /// least `sphere_blocked_from` metres meets the level (0 for every sphere, none for no sphere).
    #[derive(Default)]
    pub struct Scene {
        pub sweep: Option<Vec3>,
        pub ray_blocked: bool,
        pub sphere_blocked_from: Option<f32>,
        pub asked: RefCell<Vec<Asked>>,
    }

    impl Sweeps for Scene {
        fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
            self.asked.borrow_mut().push(Asked::Sweep { from, to, radius, mask });
            self.sweep
        }

        fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
            self.asked.borrow_mut().push(Asked::Ray { from, to, mask });
            !self.ray_blocked
        }

        fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
            self.asked.borrow_mut().push(Asked::Sphere { at, radius, mask });
            self.sphere_blocked_from.is_none_or(|least| radius < least)
        }
    }

    /// No object under any id.
    pub fn nowhere(_: u32) -> Option<[f32; 4]> {
        None
    }

    /// The ground under a pixel: x to the right and y up the screen, [`GROUND_SCALE`] metres a pixel, at any height.
    pub fn ground(pixel: [i32; 2], _height: f32) -> Option<Vec2> {
        Some(Vec2::new(
            pixel[0] as f32 * GROUND_SCALE,
            -(pixel[1] as f32) * GROUND_SCALE,
        ))
    }

    /// The options at the game's defaults.
    pub fn options() -> Options {
        Options {
            sensitivity: SENSITIVITY,
            zoom_sensitivity: ZOOM_SENSITIVITY,
            invert_x: false,
            invert_y: false,
            edge_panning: false,
        }
    }

    /// A creature at `place`, facing +y.
    pub fn target_at(place: Vec3) -> Target {
        Target {
            place,
            forward: Vec3::new(0.0, 1.0, 0.0),
            height: TALL,
            space: SPACE,
        }
    }

    /// A party member at `place`.
    pub fn member_at(place: Vec3, selected: bool) -> Member {
        Member {
            place,
            selected,
            space: SPACE,
        }
    }

    /// What a frame is given, held by value: no input, the default options, a creature at the origin, no party, no
    /// scene (every test of the level passes), the area camera's near plane and [`CLIENT`].
    pub struct Stage {
        pub input: Input,
        pub options: Options,
        pub target: Option<Target>,
        pub party: Party,
        pub scene: Option<Scene>,
        pub near: f32,
        pub client: [f32; 2],
    }

    impl Default for Stage {
        fn default() -> Self {
            Self {
                input: Input::default(),
                options: options(),
                target: Some(target_at(Vec3::ZERO)),
                party: Party::default(),
                scene: None,
                near: AREA_NEAR,
                client: CLIENT,
            }
        }
    }

    impl Stage {
        /// With a scene that answers nothing blocked until told.
        pub fn with_scene() -> Self {
            Self {
                scene: Some(Scene::default()),
                ..Self::default()
            }
        }

        pub fn around(&self) -> Around<'_> {
            Around {
                scene: self.scene.as_ref().map(|scene| scene as &dyn Sweeps),
                find: &nowhere,
                cutscene_view: None,
            }
        }

        pub fn frame(&self) -> Frame<'_> {
            Frame {
                input: self.input,
                options: self.options,
                target: self.target,
                party: &self.party,
                near: self.near,
                client: self.client,
                around: self.around(),
                ground_under: &ground,
            }
        }

        /// What the scene was asked so far, in order.
        pub fn asked(&self) -> Vec<Asked> {
            self.scene
                .as_ref()
                .map_or_else(Vec::new, |scene| scene.asked.borrow().clone())
        }

        /// The scene, which the stage has ([`Stage::with_scene`]).
        pub fn scene_mut(&mut self) -> &mut Scene {
            self.scene.as_mut().expect("a stage with a scene")
        }
    }
}

#[cfg(test)]
mod tests {

    use super::fixture::*;
    use super::*;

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

    /// `CameraRig::Update` (0x006C4C82) caps the frame's time at the manager's step (0x00C038F4) before the shake's
    /// update (0x006C4E90): a 10 s frame moves a 1 s shake on by `MANAGER_STEP` only.
    #[test]
    fn camera_rig_update_0x006c4c60_steps_the_shake_at_most_the_managers_step() {
        let mut rig = CameraRig::default();
        assert!(rig.shake.start([1.0, 0.0], [1.0, 0.0], 1.0));
        rig.update_blends(10.0);
        assert!(rig.shake.running());
        rig.shake.update(0.0);
        let p = MANAGER_STEP;
        let at = rig.shake.offset();
        assert!((at.x - p.sin() * (1.0 - p)).abs() < 1e-6, "{at:?}");
    }

    /// Fixture: a camera shake effect of `ms` milliseconds (+0x2C) with its own floats.
    fn shake_effect(ms: i32, floats: &[f32]) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            duration_ms: ms,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                floats: floats.to_vec(),
                ..crate::game::data_arrays::Lists::default()
            }),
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
        e.engine.set_floats(vec![9.0, 9.0, 9.0, 9.0]);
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
            world.standing_mut(o).unwrap().allegiance.group = group;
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

    /// `CameraRig::Update` (0x006C4CB2, 0x006C4DE0): 1 + trunc(dt / 0.015) substeps, each 0.015 s or what is left: two for
    /// 0.02 s, and eleven for the manager's 0.15 s, the last of no length.
    #[test]
    fn camera_rig_update_0x006c4c60_substeps_are_fifteen_milliseconds_then_the_remainder() {
        let steps: Vec<f32> = substeps(0.02).collect();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], SUBSTEP);
        assert!((steps[1] - 0.005).abs() < 1e-6, "{steps:?}");
        let whole: Vec<f32> = substeps(MANAGER_STEP).collect();
        assert_eq!(whole.len(), 11);
        assert!(whole[10].abs() < 1e-6, "{whole:?}");
    }

    /// `CameraControllerExplore::GetViewBlend(true)` (0x0076EAB0): 0 at and above the close view's edge and for a NaN
    /// zoom, 1 at the tactical end, and 1 less the way from that end over the band of 1.5 between.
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

    /// `EaseTacticalHeight` (0x00770030): the highest member is the highest of the whole list, wherever it stands in
    /// it, less the margin; where that is under the members' mean, the mean.
    #[test]
    fn ease_tactical_height_0x00770030_takes_the_highest_member_and_the_mean() {
        let at_height = |z: f32| fixture::member_at(Vec3::new(0.0, 0.0, z), false);
        let high_in_the_middle = [at_height(1.0), at_height(9.0), at_height(4.0)];
        assert_eq!(party_height(&high_in_the_middle), Some(9.0 - PARTY_MARGIN));
        // The highest less the margin is under the mean, (0 + 0 + 3) / 3.
        let low = [at_height(0.0), at_height(0.0), at_height(3.0)];
        assert_eq!(party_height(&low), Some(1.0));
    }

    /// Fixture: the client of the screen tests, pixels.
    const ONSCREEN_CLIENT: [f32; 2] = [800.0, 400.0];

    /// The point a metre ahead that a rig as made (at the origin, looking along +y, 60 degrees) puts at the pixel
    /// (`px`, `py`) of [`ONSCREEN_CLIENT`]: [`on_screen`]'s projection the other way.
    fn onscreen_point(px: f32, py: f32) -> Vec3 {
        let half = (degrees_to_radians(FOV_CLOSE) / 2.0).tan();
        let aspect = ONSCREEN_CLIENT[0] / ONSCREEN_CLIENT[1];
        Vec3::new(
            (px / ONSCREEN_CLIENT[0] * 2.0 - 1.0) * half * aspect,
            1.0,
            (1.0 - py / ONSCREEN_CLIENT[1] * 2.0) * half,
        )
    }

    /// `World::IsObjectOnScreen` (0x007C4D20) over `ICameraInternal::ProjectToScreen` (0x00465BB0) and
    /// `ProjectToScreenInt` (0x00465700): ndc x -1 is pixel 0 and 1 the width, ndc y 1 the top and -1 the height, each
    /// axis from its own; the pixel is truncated before `Rect::ContainsPointWithMargin` (0x0070A9B0) tests it, so a
    /// pixel on a margin is in and one on the size less the margin is out, on y as on x; with no margin (as
    /// `ObjectScreenPosition` 0x0076EBE0 asks) the whole client counts.
    #[test]
    fn on_screen_0x007c4d20_tests_the_truncated_pixel_against_the_margins_on_each_axis() {
        let rig = CameraRig::default();
        let stage = Stage {
            client: ONSCREEN_CLIENT,
            ..Stage::default()
        };
        let none = [0.0; 2];
        let (wide, edge) = ([200.0, 100.0], [1.0, 1.0]);
        let uneven = [250.0, 100.0];
        for (name, px, py, margin, want) in [
            ("x on the margin", 200.0, 200.0, wide, true),
            ("x on the width less the margin", 600.0, 200.0, wide, false),
            ("y on the margin", 400.0, 100.0, wide, true),
            ("y on the height less the margin", 400.0, 300.0, wide, false),
            ("the first pixel of x", 0.25, 200.0, none, true),
            ("the last pixel of x", 799.75, 200.0, none, true),
            ("the first pixel of y", 400.0, 0.25, none, true),
            ("the last pixel of y", 400.0, 399.75, none, true),
            ("past the width", 800.25, 200.0, none, false),
            ("past the height", 400.0, 400.25, none, false),
            ("the first pixel of x under a margin of one", 0.25, 200.0, edge, false),
            ("the last pixel of x under a margin of one", 799.75, 200.0, edge, false),
            ("the first pixel of y under a margin of one", 400.0, 0.25, edge, false),
            ("the last pixel of y under a margin of one", 400.0, 399.75, edge, false),
            ("a quarter pixel inside the left margin", 250.25, 200.0, uneven, true),
            ("a quarter pixel outside the left margin", 249.75, 200.0, uneven, false),
            ("a quarter pixel inside the right margin", 549.75, 200.0, uneven, true),
            ("a quarter pixel outside the right margin", 550.25, 200.0, uneven, false),
            ("a quarter pixel inside the top margin", 400.0, 100.25, uneven, true),
            ("a quarter pixel outside the top margin", 400.0, 99.75, uneven, false),
            ("a quarter pixel inside the bottom margin", 400.0, 299.75, uneven, true),
            (
                "a quarter pixel outside the bottom margin",
                400.0,
                300.25,
                uneven,
                false,
            ),
            ("near the right edge and the top", 799.5, 10.0, none, true),
            ("near the left edge and the bottom", 10.0, 399.5, none, true),
            ("x inside, y near the bottom", 600.0, 399.5, none, true),
            ("x inside, y past the height", 10.0, 600.0, none, false),
            ("ndc x -1 is pixel 0", 0.0, 200.0, none, true),
            ("ndc x 0 is the middle", 400.0, 200.0, none, true),
            ("ndc x 1 is the width", 800.0, 200.0, none, false),
            ("ndc x -1 under a margin of one", 0.0, 200.0, [1.0, 0.0], false),
            ("ndc y 1 is pixel 0", 400.0, 0.0, none, true),
            ("ndc y -1 is the height", 400.0, 400.0, none, false),
            ("ndc y 1 under a margin of one", 400.0, 0.0, [0.0, 1.0], false),
        ] {
            assert_eq!(
                on_screen(&rig, &stage.frame(), onscreen_point(px, py), margin),
                want,
                "{name}"
            );
        }
    }

    /// `ICameraInternal::ProjectToScreen` (0x00465BB0, its clip z at 0x00465C5A) as `World::IsObjectOnScreen`
    /// (0x007C4D20) reads it: a point exactly on the near plane is on the screen, the near plane is the one the frame
    /// gives, and there is no far clip.
    #[test]
    fn on_screen_0x00465bb0_clips_at_the_frames_near_plane_and_not_at_a_far_one() {
        /// Fixture: a near plane other than the area camera's, and a distance past any far plane, metres.
        const OTHER_NEAR: f32 = 1.0;
        const VERY_FAR: f32 = 1.0e6;
        let rig = CameraRig::default();
        for (name, near_plane, ahead, want) in [
            ("on the near plane", AREA_NEAR, AREA_NEAR, true),
            ("past any far plane", AREA_NEAR, VERY_FAR, true),
            ("inside the frame's own near plane", OTHER_NEAR, 0.5, false),
            ("on the frame's own near plane", OTHER_NEAR, OTHER_NEAR, true),
        ] {
            let stage = Stage {
                client: ONSCREEN_CLIENT,
                near: near_plane,
                ..Stage::default()
            };
            assert_eq!(
                on_screen(&rig, &stage.frame(), Vec3::new(0.0, ahead, 0.0), [0.0; 2]),
                want,
                "{name}"
            );
        }
    }

    /// `IsObjectOnScreen` (0x007C4D20) projects with the scene camera, which `FrameUpdate` (0x005D7560) has turned by
    /// the shake: a point at the centre of the unshaken view leaves the screen while a shake turns the view a quarter
    /// round, and every answer is the one of a rig turned as the shake turns it.
    #[test]
    fn is_object_on_screen_0x007c4d20_sees_through_the_shaken_view() {
        /// Fixture: a shake whose second step's x offset is sin(5 pi x 0.1) x 2 x (1 - 0.1) = 1.8, a yaw of 90 degrees.
        const FREQUENCY: f32 = 5.0 * std::f32::consts::PI;
        const AMPLITUDE: f32 = 2.0;
        const STEP: f32 = 0.1;
        let stage = Stage::default();
        let ahead = Vec3::new(0.0, 30.0, 0.0);
        let mut rig = CameraRig::default();
        assert!(on_screen(&rig, &stage.frame(), ahead, [0.0; 2]));
        assert!(rig.shake.start([FREQUENCY, 0.0], [AMPLITUDE, 0.0], 1.0));
        rig.shake.update(STEP);
        rig.shake.update(STEP);
        assert!(
            (rig.shake.view_turn().0 - 90.0).abs() < 1e-3,
            "{:?}",
            rig.shake.view_turn()
        );
        assert!(!on_screen(&rig, &stage.frame(), ahead, [0.0; 2]));
        let mut turned = CameraRig::default();
        turned.orientation = rig.view_orientation();
        for p in [
            ahead,
            Vec3::new(-30.0, 0.0, 0.0),
            Vec3::new(30.0, 0.0, 0.0),
            Vec3::new(-30.0, 5.0, 3.0),
        ] {
            assert_eq!(
                on_screen(&rig, &stage.frame(), p, [0.0; 2]),
                on_screen(&turned, &stage.frame(), p, [0.0; 2]),
                "{p:?}"
            );
        }
    }

    /// `AddWheelZoomIn` (0x007EDB60) and `AddWheelZoomOut` (0x007EDB90), from the explore mode's handlers of
    /// `CameraZoomInMessage` (0x0070BD70) and `CameraZoomOutMessage` (0x0070BD90): a notch either way counts only
    /// while input 0x17, the zoom-in key, is up, so a frame's mixed notches with the key down sum to nothing.
    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_gives_way_to_the_zoom_in_key() {
        assert_eq!(crate::input::tables::NumberedInput::ControlCameraZoomIn as u8, 0x17);
        for (name, notch, held, want) in [
            ("in, the key up", 1, false, 1),
            ("in, the key down", 1, true, 0),
            ("out, the key up", -1, false, -1),
            ("out, the key down", -1, true, 0),
        ] {
            assert_eq!(wheel_notch(notch, held), want, "{name}");
        }
        let mixed = |held| wheel_notch(1, held) + wheel_notch(-1, held) + wheel_notch(-1, held);
        assert_eq!(mixed(false), -1);
        assert_eq!(mixed(true), 0);
    }
}
