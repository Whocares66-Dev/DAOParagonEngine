//! Camera slice geometry and the sun's light-space axes.

use paragon_math::math::Vec3;

/// The most a sun's way is from straight up before it is held there (`s_lightAngleLimit`, the float at 0x00BF2090), in
/// radians.
pub const STEEPEST: f32 = 0.6;

/// The place whose room is the scene's focus: the controlled creature's, and while a cut runs the camera rig's
/// (`GameModeCutscene::Update` 0x00692C60 compares the scene's focus with `CCArea::RoomAt` of the rig's place, rig
/// +0x70, at 0x00692CCD and sets it where they differ, every update the cut is running).
pub fn focus_place(creature: Vec3, cutscene_camera: Option<Vec3>) -> Vec3 {
    cutscene_camera.unwrap_or(creature)
}

/// `Renderer::ShadowMaps::SetLightDirection` (0x00452A90): the sun's frame for light going `going`, its rows across,
/// up, and toward the sun. The way is made unit by `Vector3::Normalized` (0x00451A30, called at 0x00452ABD: (1, 0, 0)
/// for no way); where the arc cosine of its z (0x00452ADF) is past [`STEEPEST`] (the limit less than the angle,
/// 0x00452AF0, so a NaN angle holds nothing) its z becomes minus the limit's cosine (0x00452AFB to 0x00452B14) and it
/// is made unit again (0x00452B1A). The second row is (1, 0, 0) x the way and the first the way x that, each through
/// `Normalized`.
pub fn set_light_direction(going: Vec3) -> [Vec3; 3] {
    let mut d = going.normalized();
    if STEEPEST < f64::from(d.z).acos() as f32 {
        d.z = -f64::from(STEEPEST).cos() as f32;
        d = d.normalized();
    }
    let a = Vec3::X.cross(d).normalized();
    let b = d.cross(a).normalized();
    [b, a, -d]
}

/// The view's camera as `BuildFrustum` (0x00451DB0) asks it (a `Renderer::PerspectiveCamera`): its place (slot 0x38,
/// `GetPosition`), its forward and right (slots 0x2C and 0x34, `GetForward` and `GetRight`), its field of view in
/// radians (slot 0x84, `GetFieldOfView`, the vertical one) and its aspect ratio (slot 0x1C, `GetAspectRatio`, width
/// over height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewCamera {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub fov: f32,
    pub aspect: f32,
}

/// A view slice as `BuildFrustum` (0x00451DB0) leaves it on the partition: its eight corners (+0xD0, near first, each
/// plane top left, top right, bottom right, bottom left) and its centre (+0x690).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceFrustum {
    pub corners: [Vec3; 8],
    pub centre: Vec3,
}

/// `Renderer::ShadowMaps::Partition::BuildFrustum` (0x00451DB0): the slice of `camera`'s view from `near` (+0xC0) to
/// `far` (+0xC4). Up is right x forward (0x00451E8B to 0x00451EDB, not made unit); each plane's half height is its
/// distance times the tangent of half the field of view (0x00451E19) and its half width that times the aspect
/// (0x00451E65; no aspect correction). A plane's corners are its centre, the camera's place plus the distance along
/// forward, plus and less those (0x00451F97 to 0x0045206C near, 0x00452141 to 0x004521F1 far). The centre is the near
/// plus half the way to the far, along forward (0x00452278 to 0x004522CB).
pub fn build_frustum(camera: &ViewCamera, near: f32, far: f32) -> SliceFrustum {
    let ViewCamera {
        position,
        forward,
        right,
        fov,
        aspect,
    } = *camera;
    let tangent = f64::from(fov * 0.5).tan() as f32;
    let up = right.cross(forward);
    let plane = |distance: f32| {
        let half_height = tangent * distance;
        let (across, rise) = (right * (half_height * aspect), up * half_height);
        let centre = forward * distance + position;
        [
            rise + centre - across,
            rise + centre + across,
            centre - rise + across,
            centre - rise - across,
        ]
    };
    let ([a, b, c, d], [e, f, g, h]) = (plane(near), plane(far));
    let middle = (far - near) * 0.5 + near;
    SliceFrustum {
        corners: [a, b, c, d, e, f, g, h],
        centre: forward * middle + position,
    }
}

#[cfg(test)]
mod tests;
