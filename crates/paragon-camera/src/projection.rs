//! Pure camera geometry, projection, substep slicing, and viewport query helpers.

use crate::camera_rig::CameraRig;
use crate::constants::{
    BEHIND_TURN_DEGREES, CLOSE_VIEW_ZOOM, EDGE_PIXELS, NDC_HALF, PARTY_HEIGHT_KEEP, ROOF_CUTOFF_DEFAULT,
    ROOF_CUTOFF_HEIGHTS, SUBSTEP,
};
use crate::types::{Frame, Member};
use paragon_math::math::Vec3;
use paragon_math::math::angle::degrees_to_radians;

/// `Vector3::FromSpherical` (0x004D4990): the point at `radius` from the origin, `yaw` from +x toward +y and `pitch`
/// from straight above (+z): r (sin p cos y, sin p sin y, cos p). The orbit's place about its pivot.
pub fn from_spherical(radius: f32, yaw: f32, pitch: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = f64::from(yaw).sin_cos();
    let (sin_pitch, cos_pitch) = f64::from(pitch).sin_cos();
    Vec3::new(
        radius * cos_yaw as f32 * sin_pitch as f32,
        sin_yaw as f32 * radius * sin_pitch as f32,
        radius * cos_pitch as f32,
    )
}

/// `Vector3::ToSpherical` (0x004D4A40): a point's radius, yaw and pitch, the other way from [`from_spherical`]; a point
/// at the origin has a pitch of 0.
pub fn to_spherical(point: Vec3) -> (f32, f32, f32) {
    let radius = point.length();
    let yaw = f64::from(point.y).atan2(f64::from(point.x)) as f32;
    let pitch = if radius > 0.0 {
        f64::from((point.z / radius).clamp(-1.0, 1.0)).acos() as f32
    } else {
        0.0
    };
    (radius, yaw, pitch)
}

/// The lengths of the substeps `CameraRig::Update` (0x006C4C60) cuts a frame of `dt` seconds (already at most the rig's
/// longest step) into: 1 + trunc(dt / 0.015) of them (0x006C4CB2), each the time left if that is under 0.015, else
/// 0.015, the time left falling by 0.015 after each (0x006C4DE0). On a whole multiple of 0.015 the last one is of no
/// length.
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

/// A wheel notch's worth of the zoom (`AddWheelZoomIn` 0x007EDB60, `AddWheelZoomOut` 0x007EDB90, from the explore
/// mode's `CameraZoomInMessage` and `CameraZoomOutMessage` handlers 0x0070BD70 and 0x0070BD90): the notch counts only
/// while input 23 (the zoom-in key) is not down, for the out notch too.
pub fn wheel_notch(notch: i32, zoom_in_held: bool) -> i32 {
    if zoom_in_held { 0 } else { notch }
}

/// Where the screen's edge pans (`ReadInput` 0x007EE515-0x007EE5D6, its own test of the cursor against the client
/// rectangle): x -1 within the pixels of the left edge, 1 of the right; y 1 of the top, -1 of the bottom.
/// Either coordinate equal to the unavailable-cursor sentinel -1 clears both axes (0x007EE5B0..0x007EE671).
pub fn edge_pan(at: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    if at.contains(&-1.0) {
        return [0.0; 2];
    }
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

/// The party's height the tactical view looks at (`EaseTacticalHeight` 0x00770030): max(the highest member's z less the
/// allowed drop, the members' mean z); none without members. The drop is the vertical range, the cosine of the tactical
/// pitch in the game's radians (`cosf` of 45 x 0.017453279346227646) times the far radius, less
/// [`PARTY_HEIGHT_KEEP`] of it, and not under 0.
pub fn party_height(members: &[Member]) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let mut top = f32::MIN;
    let mut sum = 0.0f32;
    for member in members {
        let z = member.place.z;
        top = top.max(z);
        sum += z;
    }
    let mean = sum / members.len() as f32;
    let vertical = f64::from(degrees_to_radians(crate::TACTICAL_PITCH)).cos() as f32 * crate::FAR_RADIUS;
    Some((top - (vertical - PARTY_HEIGHT_KEEP * vertical).max(0.0)).max(mean))
}

/// `CameraControllerBase::TurnBehind` (0x007EE880): the rig's yaw that puts the camera behind a creature whose forward
/// is `forward`: its bearing (`Vector3::ToAngle` 0x004EE570) plus [`BEHIND_TURN_DEGREES`], wrapped into 0..360
/// (`Angle::Wrap` 0x004EDD70), in radians.
pub fn turn_behind(forward: Vec3) -> f32 {
    let degrees = paragon_math::math::angle::wrap_degrees(forward.to_angle() + BEHIND_TURN_DEGREES, 0.0, 360.0);
    degrees_to_radians(degrees)
}

/// `Rect::ContainsPointWithMargin` (0x0070A9B0): the point `p` is in the rect at `origin` (left +0, top +4) of `size`
/// (width +8, height +0xC) less `margin` from each end of its axis: on each, from origin + margin inclusive, up to
/// short of origin + size - margin. The exe's are ints, its sums exact: the callers give whole pixels, which keep the
/// floats' sums as exact.
pub fn contains_point_with_margin(origin: [f32; 2], size: [f32; 2], p: [f32; 2], margin: [f32; 2]) -> bool {
    origin[0] + margin[0] <= p[0]
        && p[0] < size[0] - margin[0] + origin[0]
        && origin[1] + margin[1] <= p[1]
        && p[1] < size[1] - margin[1] + origin[1]
}

/// Precomputed camera projection basis for repeated [`on_screen`] checks against the same camera pose within a frame.
#[derive(Clone, Copy)]
pub(crate) struct ScreenProjector {
    eye: Vec3,
    right: Vec3,
    forward: Vec3,
    up: Vec3,
    near: f32,
    client: [f32; 2],
    half: f32,
    aspect: f32,
}

impl ScreenProjector {
    pub(crate) fn new(rig: &CameraRig, frame: &Frame) -> Self {
        let view = rig.view_orientation();
        Self {
            eye: Vec3::new(rig.place[0], rig.place[1], rig.place[2]),
            right: view.x_axis(),
            forward: view.y_axis(),
            up: view.z_axis(),
            near: frame.near,
            client: frame.client,
            half: f64::from(degrees_to_radians(rig.fov) / 2.0).tan() as f32,
            aspect: frame.client[0] / frame.client[1].max(1.0),
        }
    }

    /// [`is_object_on_screen`] of `p` by the rig's camera.
    pub(crate) fn contains(&self, p: Vec3, margin: [f32; 2]) -> bool {
        let from_eye = p - self.eye;
        let (x, y, depth) = (
            from_eye.dot(self.right),
            from_eye.dot(self.up),
            from_eye.dot(self.forward),
        );
        // The near-plane test uses clip z (0x00465C5A).
        let ndc = [x / (depth * self.half * self.aspect), y / (depth * self.half)];
        let pixel = viewport_pixel(ndc, self.client);
        is_object_on_screen(
            (!depth.is_nan()).then_some((pixel, depth >= self.near)),
            self.client,
            margin,
        )
    }
}

/// ProjectToScreen (0x00465C8F-0x00465CCB) rounds each viewport operation to 24 bits before pixel truncation.
pub fn viewport_pixel([x, y]: [f32; 2], [width, height]: [f32; 2]) -> [f32; 2] {
    [(x * NDC_HALF + NDC_HALF) * width, (NDC_HALF - y * NDC_HALF) * height]
}

/// `World::IsObjectOnScreen` (0x007C4D20): a place as a camera projects it (`ICameraInternal::ProjectToScreen`
/// 0x00465BB0: its pixel, stored as a float, and whether it is in front, the flag tested at 0x007C4DD2; none where it
/// has no projection) is on the screen where it is in front and its whole pixel (each axis truncated toward zero,
/// `ProjectToScreenInt` 0x00465700) is in the client rectangle of `size` from (0, 0), `margin` in from each side
/// (`Rect::ContainsPointWithMargin` 0x0070A9B0 at 0x007C4E04). The projection is the camera's: the rig's
/// ([`on_screen`]) or the host's drawn camera.
///
/// Left: the null-object check (0x007C4D31), every caller holding the place it asks about.
pub fn is_object_on_screen(projected: Option<([f32; 2], bool)>, size: [f32; 2], margin: [f32; 2]) -> bool {
    projected.is_some_and(|(pixel, front)| {
        front && contains_point_with_margin([0.0; 2], size, pixel.map(f32::trunc), margin)
    })
}

/// [`is_object_on_screen`] by the camera as the rig last placed it, which is the camera last drawn, turned by the
/// shake as `FrameUpdate` (0x005D7560) turned it ([`CameraRig::view_orientation`]).
pub fn on_screen(rig: &CameraRig, frame: &Frame, p: Vec3, margin: [f32; 2]) -> bool {
    ScreenProjector::new(rig, frame).contains(p, margin)
}

/// `IsCameraAboveRoofCutoff` (0x0076F6E0): the camera's height over the orbit's focus (`rise`: the rig's place, +0x70,
/// less the focus, z alone) more than the area's cutoff height (+0xA0, [`get_roof_cutoff_height`]), strictly; a NaN is
/// not above.
pub fn is_camera_above_roof_cutoff(rise: f32, cutoff: f32) -> bool {
    rise > cutoff
}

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
