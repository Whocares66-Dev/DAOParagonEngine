//! Camera constants matching `DAOrigins.exe` globals and tuning values.

use std::f32::consts::FRAC_1_SQRT_2;

/// `g_closeDistance` (0x00C0E010) and `g_farDistance` (0x00C0E00C): the orbit's radius at the close and the tactical
/// end, metres, which `CameraControllerExplore::Update` (0x007714B0) writes into the controller every frame.
pub const CLOSE_RADIUS: f32 = 3.0;
pub const FAR_RADIUS: f32 = 20.0;
/// `CameraControllerExplore::s_closeViewZoom` (0x00C0DFFC): the eased zoom (-1 to 1) under which the view is the
/// tactical one (`UpdateViewSwitch` 0x0076FBF0), which is 0.75 on the rig's 0 to 1.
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
/// The area camera's near plane (`EclipseGame::CreateScene` 0x0040AE60: the float at 0x00ADEEA8, handed at 0x0040AF82
/// to `SceneCamera::SetNearFar` 0x00537780 and `ICameraInternal::SetNearFar` 0x00465670, read back by `GetNear`
/// 0x00465750).
pub const AREA_NEAR: f32 = 0.15;
/// The half `ICameraInternal::ProjectToScreen` (0x00465BB0, the double at 0x00AE70F8) scales and shifts the projected x
/// and y by into the viewport.
pub const NDC_HALF: f32 = 0.5;
/// The rig's substep (0x00B107E8) and its longest step (0x00C038F4, the float 0x3E199999: one step under 0.15, whose
/// quotient by the substep rounds to 10 in the single precision D3D9 leaves the x87 in, no `D3DCREATE_FPU_PRESERVE`
/// being asked by `D3DGraphicsDriverManager`, so a capped frame is eleven substeps, as [`crate::substeps`] cuts it),
/// seconds.
pub const SUBSTEP: f32 = 0.015;
pub const MANAGER_STEP: f32 = 0.149_999_99;
/// Degrees of view turn per unit of the shake's offset: the double at 0x00B00610 that `FrameUpdate` (0x005D7560)
/// multiplies it by.
pub const SHAKE_DEGREES: f32 = 50.0;
/// The step the load-time sites give the controller's update and the rig's (`GameModeLoading::Enter` 0x006C5950,
/// `BeginFade` 0x006C60F0, `CCArea::ReadFromSave` 0x006882C0) and `ResetBehind` (0x00770FF0) the party's height: the
/// float 65505 at 0x00B07ECC. It ends every ease at once, and the base update tells it from a frame's step by its
/// value.
pub const SETTLE_STEP: f32 = 65505.0;

/// The wheel's step a notch over `MouseZoomSensitivity` (0x00C0E008), and the zoom keys' notches a second over it
/// (0x00B02CD0).
pub const ZOOM_STEP: f32 = 0.05;
pub const ZOOM_KEY_RATE: f32 = 5.0;
/// `UpdatePitch::s_closeViewMinPitchDegrees` (0x00C0E050) and `s_closeViewMaxPitchDegrees` (0x00C0E054): the close
/// view's pitch limits, degrees.
pub const PITCH_MIN: f32 = 30.0;
pub const PITCH_MAX: f32 = 150.0;
/// The orbit's lag (`UpdateOrbit` 0x006C2C20): v += (60 x rate - 20 x v) x h.
pub(crate) const ORBIT_GAIN: f32 = 60.0;
pub(crate) const ORBIT_DAMP: f32 = 20.0;
/// The rig's zoom ease (`UpdateOrbit`): the speed's gain a unit of gap a second (0x00C038D4) and its top (0x00C038D0).
pub(crate) const ZOOM_EASE_GAIN: f32 = 20.0;
pub(crate) const ZOOM_EASE_MAX: f32 = 2.0;
/// A mickey's rate over the sensitivity and the frame's seconds (`ReadInput` 0x007EDC60: 0.04 at 0x00B24560, 0.05 at
/// 0x00AF70B0), and the rate's clamp (0x00B24558).
pub const MICKEY: f32 = 0.04 * 0.05;
pub const ORBIT_RATE_MAX: f32 = 20.0;
/// `ReadInput`'s least step for the mouse and the keys (the 1e-6 at 0x00B24554): at or under it only the analog inputs
/// are read, which are left out.
pub(crate) const MIN_INPUT_STEP: f32 = 1e-6;
/// The turn keys' rate (`ReadInput` 0x007EE26D-0x007EE3F9): at once 0.1, growing 3 a second to 1.
pub(crate) const KEY_TURN_START: f32 = 0.1;
pub(crate) const KEY_TURN_GAIN: f32 = 3.0;
/// The pitch keys' rate (0x00AE7128).
pub const TILT_KEY_RATE: f32 = 0.4;

/// The pull-in capsule's and the clearance sphere's radius (0x3E800000) and their mask (level geometry, placeables,
/// trees); the wide sphere's scale (`CameraRig::IsSphereClear` 0x006C28B0, 10.0 at 0x00C038F0) and the tactical ray's
/// mask (`IsTacticalViewClear` 0x0076F380).
pub const PULL_RADIUS: f32 = 0.25;
pub const PULL_MASK: u32 = 0x1024;
pub(crate) const WIDE_SCALE: f32 = 10.0;
pub(crate) const TACTICAL_RAY_MASK: u32 = 0x20;
/// The pull-in's speed in (0x00C038E4), the release's top speed (0x00C038E0), its gain a second (0x00C038D8) and the
/// band's factor on it (0x00C038DC).
pub(crate) const PULL_IN: f32 = 15.0;
pub(crate) const RELEASE_MAX: f32 = 15.0;
pub(crate) const RELEASE_GAIN: f32 = 10.0;
pub(crate) const RELEASE_BAND: f32 = 30.0;
/// The pull-in's smallness (the float 1e-6 at 0x00B107FC): a squared move, a difference of pulls or a pull under it
/// counts as none.
pub(crate) const PULL_EPSILON: f32 = 1e-6;
/// `ApplyPullInHit`'s back-move test: a move's dot with the look under the float 0.0 at 0x00B190A4 is against it.
pub(crate) const PULL_BACK_DOT: f32 = 0.0;
/// The seconds the close view's resume pitch eases over (`UpdatePitch` 0x0076F1B0, 0x00C0E01C) and the gap, degrees,
/// under which it is put on its goal (0x00B1D930).
pub(crate) const CLOSE_PITCH_EASE: f32 = 0.1;
pub(crate) const CLOSE_PITCH_EPSILON: f32 = 1e-6;

/// How far under the party's highest member its height may be (0.25 x 20 m x cos 45: 0x00C0E00C, 0x00C0E014,
/// 0x00C0E034).
pub(crate) const PARTY_MARGIN: f32 = 0.25 * 20.0 * FRAC_1_SQRT_2;
/// `ScreenEdgePanningPixels` (DebugOptions' default, 0x006F9140).
pub(crate) const EDGE_PIXELS: f32 = 1.0;
/// `s_arrowPanSpeed` (0x00C0E020): the pan keys' and the screen's edge's pan, m/s.
pub const PAN_SPEED: f32 = 20.0;
/// `PartyInView`'s margin past a member's personal space (0x00C0E024), and the least length of the way it lengthens.
pub(crate) const MEMBER_MARGIN: f32 = 0.5;
pub(crate) const MIN_WAY: f32 = 1e-6;
/// The margins `ObjectScreenPosition` (0x0076EBE0) gives `IsObjectOnScreen`: none.
pub(crate) const NO_MARGIN: [f32; 2] = [0.0; 2];
/// `KeepInView`'s margins as fractions of the client: a hostile target's (0x00C0E030) and a selected member's
/// (0x00C0E02C).
pub(crate) const HOSTILE_MARGIN: f32 = 0.33;
pub(crate) const SELECTED_MARGIN: f32 = 0.25;
/// `EaseFocusBackToTarget` (0x0076F470): the distance past which the focus is not eased (0x00B03BF8).
pub(crate) const BACK_FAR: f32 = 60.0;
/// The focus ease's length at no distance (0x00C0E044), its least (0x00C0E048), and the distance past which a change of
/// creature cuts (0x00C0E04C).
pub(crate) const FOCUS_EASE_SECONDS: f32 = 0.6;
pub(crate) const FOCUS_EASE_MIN_SECONDS: f32 = 0.3;
pub(crate) const FOCUS_EASE_MAX_DISTANCE: f32 = 15.0;
/// `PullToParty`'s acceleration (0x00C0E038), its least squared pan (0x00B1D930) and the squared distance its search
/// for the nearest member starts from (0x00B07ECC).
pub(crate) const PARTY_PULL: f32 = 30.0;
pub(crate) const PAN_MIN_SQ: f32 = 1e-6;
pub(crate) const NEAREST_START: f32 = 65505.0;
/// The time the party's height closes its gap over (0x00C0E03C) and the gap it is put on its goal under (0x00B1D930).
pub(crate) const PARTY_EASE: f32 = 0.33;
pub(crate) const PARTY_SNAP: f32 = 1e-6;
/// The time the pivot's height closes its gap to the creature's over (0x00C11C30) and the gap it is put on it under
/// (0x00B24554).
pub(crate) const TARGET_HEIGHT_EASE_SECONDS: f32 = 0.15;
pub(crate) const TARGET_HEIGHT_SNAP: f32 = 1e-6;
/// The three quarters of a turn `TurnBehind` adds to the creature's bearing (the double 270.0 at 0x00B10808): the
/// bearing counts from +y, the yaw from +x, and the camera stands on the far side from the creature's forward.
pub(crate) const BEHIND_TURN_DEGREES: f32 = 270.0;

/// The roofs' cutoff heights (metres) by the area's EnvAreaCutoffHeight, `GetRoofCutoffHeight::s_roofCutoffHeights`
/// (0x00B1D91C).
pub const ROOF_CUTOFF_HEIGHTS: [f32; 3] = [3.0, 4.0, 5.5];

/// The roofs' cutoff height (metres) where no entry of [`ROOF_CUTOFF_HEIGHTS`] is taken (0x00B1D924).
pub const ROOF_CUTOFF_DEFAULT: f32 = 5.5;
