//! The area camera's projection as the game builds it, the pixel-aspect factor, and the cursor's pick as the segment the
//! game casts (`Renderer::PerspectiveCamera`, DAOLib's read of the renderer's cameras).
//!
//! - **The projection** (`BuildProjection` 0x00A25AD0, the builder 0x004D3A60): the stored field of view is the whole
//!   vertical angle; with `c = 1 / tan(fov / 2)`, m00 = c / (aspect x factor), m11 = c, m22 = far / (near - far), m23 =
//!   near x far / (near - far), m32 = -1: right-handed, looking down -Z, depth 0 at the near plane and 1 at the far one.
//!   Bevy builds its own from the camera's `PerspectiveProjection` (the same angle and aspect; reversed depth and no far
//!   plane, which the picture does not show), so [`projection`] is the game's, for the maths that is not Bevy's.
//! - **The pixel-aspect factor** (`GetAspectCorrection` 0x00A25AA0, the driver's +0x7368, set by
//!   `UpdateAspectCorrection` 0x0086A500): multiplies the aspect only, never the angle, in the projection (0x00A25AF7), the
//!   frustum corners (0x00A25D77) and the screen ray (0x00A263C5); the area's camera only (the portraits' and the
//!   paperdoll's have it off). 1.0 in a window and at the native mode; (display w/h) / (back buffer w/h) in a fullscreen
//!   mode the display stretches, when that is over 5 per cent from 1 and `DisableAspectRatioCorrection` is 0. Paragon has no
//!   stretched fullscreen, so [`PixelAspect`] is 1.0 and the camera's projection is Bevy's own; the factor is applied
//!   where Paragon casts the game's pick, and the tree culler (which reads the plain aspect, 0x00A24404) needs none.
//! - **The pick is a segment** (`SceneCamera::ScreenPointToRay` 0x00537870, thunk of `UnprojectScreenPoint` 0x00A262D0): a pixel to `nx = 2x / w - 1`, `ny = 1 - 2y / h`, the
//!   near point at `(nx, ny)` scaled by `d tan(fov / 2)` (x also by the aspect and the factor) at `d` = the near plane,
//!   z = -d, and the far one likewise at the far plane, each through the camera's world matrix. A near or far of exactly 0
//!   is replaced by 0.1 (0x00A2635B-0x00A26395). The area's near and far are 0.15 and 4000 (render-30), so nothing
//!   beyond 4000 m is met.

use bevy::prelude::*;

/// The area camera's near and far planes (`SceneCamera` creation, 0x0040AE60, through `SceneCamera::SetNearFar` 0x00537780
/// and `ICameraInternal::SetNearFar` 0x00465670, read back by `GetNear` 0x00465750, `GetFar` 0x00465760 and `SceneCamera::GetFar`
/// 0x005377C0).
pub const AREA_NEAR: f32 = 0.15;
pub const AREA_FAR: f32 = 4000.0;

/// The scene camera's near and far planes now: the area's ([`AREA_NEAR`], [`AREA_FAR`]) until the fly camera mode is entered, its own
/// while it lasts, and 0.25 and 4000 after it (`GameModeFlyCam::Enter` 0x0076D4A0, `Leave` 0x0076D560). The camera's projection and
/// the cursor's pick both read it ([`apply_clip`], [`cursor_segment`]).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SceneClip {
    pub near: f32,
    pub far: f32,
}

impl Default for SceneClip {
    fn default() -> Self {
        Self {
            near: AREA_NEAR,
            far: AREA_FAR,
        }
    }
}

/// The scene camera's projection takes the clip planes the mode switches set (0x0076D560's call through the camera's slot 0x18).
pub fn apply_clip(
    clip: Res<SceneClip>,
    mut cameras: Query<&mut Projection, With<crate::render::render_path::PathCamera>>,
) {
    if !clip.is_changed() {
        return;
    }
    for mut projection in &mut cameras {
        if let Projection::Perspective(p) = projection.as_mut() {
            p.near = clip.near;
            p.far = clip.far;
        }
    }
}

/// The pixel-aspect factor of the area's camera (`D3DGraphicsDriver` +0x7368): 1.0 unless a stretched fullscreen mode sets it
/// ([`pixel_aspect`]).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct PixelAspect(pub f32);

impl Default for PixelAspect {
    fn default() -> Self {
        Self(1.0)
    }
}

/// `UpdateAspectCorrection` (0x0086A500): the factor for a display mode of `display` pixels under a back buffer of `back`.
/// 1.0 windowed, with the correction disabled, or when the two aspects are within 0.05 (the ratio's distance from 1, kept
/// only when strictly over it).
#[cfg_attr(not(test), allow(dead_code))] // for a stretched fullscreen mode, which Paragon does not offer
pub fn pixel_aspect(display: (u32, u32), back: (u32, u32), fullscreen: bool, disabled: bool) -> f32 {
    if !fullscreen || disabled || display.0 == 0 || display.1 == 0 || back.0 == 0 || back.1 == 0 {
        return 1.0;
    }
    let ratio = (display.0 as f32 / back.0 as f32) / (display.1 as f32 / back.1 as f32);
    if (1.0 - ratio).abs() > 0.05 { ratio } else { 1.0 }
}

/// A plane distance as the camera takes it: a zero is 0.1 (0x00A2635B-0x00A26395).
fn plane(d: f32) -> f32 {
    if d == 0.0 { 0.1 } else { d }
}

/// The game's projection matrix (`ICameraInternal::GetProjectionMatrix` 0x00465AA0 rebuilds it when its near/far/field changed; `0x004D3A60`, column vectors: `clip = M * (x, y, z, 1)`), for a vertical angle `fov`
/// (radians), the viewport's `aspect`, the pixel-aspect `factor`, and the planes.
#[cfg_attr(not(test), allow(dead_code))] // the game's matrix, for the maths that is not Bevy's
pub fn projection(fov: f32, aspect: f32, factor: f32, near: f32, far: f32) -> Mat4 {
    let cot = 1.0 / (fov / 2.0).tan();
    Mat4::from_cols(
        Vec4::new(cot / (aspect * factor), 0.0, 0.0, 0.0),
        Vec4::new(0.0, cot, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

/// A segment of the world: where a pick's cast starts and ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub from: Vec3,
    pub to: Vec3,
}

impl Segment {
    /// The ray along it, none where it has no length.
    pub fn ray(&self) -> Option<Ray3d> {
        Dir3::new(self.to - self.from)
            .ok()
            .map(|direction| Ray3d::new(self.from, direction))
    }
}

/// The near and far points, in the camera's own space (looking down -Z), of the pixel at normalised `(nx, ny)` (y up).
fn camera_space(fov: f32, aspect: f32, factor: f32, near: f32, far: f32, ndc: Vec2) -> (Vec3, Vec3) {
    let half = (fov / 2.0).tan();
    let point = |d: f32| {
        let h = d * half;
        Vec3::new(ndc.x * h * aspect * factor, ndc.y * h, -d)
    };
    (point(plane(near)), point(plane(far)))
}

/// The segment the game casts for the cursor at `at` (the window's logical pixels): `UnprojectScreenPoint` (0x00A262D0)
/// on the camera as it stands, from its near plane to its far one ([`SceneClip`]). The angle and the aspect are the projection's
/// own (Bevy's matrix, the angle and the aspect it was built from), so the camera's viewport (a pillarbox's) is the
/// aspect's.
pub fn cursor_segment(
    camera: &Camera,
    eye: &GlobalTransform,
    at: Vec2,
    factor: f32,
    planes: SceneClip,
) -> Option<Segment> {
    let ndc = camera.viewport_to_ndc(at).ok()?;
    let clip = camera.clip_from_view();
    // m11 = cot(fov / 2), m00 = cot / aspect.
    let (cot, wide) = (clip.y_axis.y, clip.x_axis.x);
    if cot <= 0.0 || wide <= 0.0 {
        return None;
    }
    let fov = 2.0 * (1.0 / cot).atan();
    let (near, far) = camera_space(fov, cot / wide, factor, planes.near, planes.far, ndc);
    let world = eye.affine();
    Some(Segment {
        from: world.transform_point3(near),
        to: world.transform_point3(far),
    })
}

/// The half `ICameraInternal::ProjectToScreen` (0x00465BB0) scales and shifts the projected x and y by into the viewport.
const NDC_HALF: f32 = 0.5;

/// The camera's projection (`ICameraInternal::ProjectToScreen` 0x00465BB0): the picture's pixel of a point in Bevy's space,
/// y down, the viewport's offset not added, and whether it is in front (clip z past the near plane; Bevy's reversed depth
/// puts that at z <= 1). It does not say whether the pixel is inside the picture. `size` is the picture's size in pixels.
/// None only where the point has no projection at all (Bevy's NaN), not for a point behind the camera.
pub(crate) fn project_to_screen(camera: &Camera, eye: &GlobalTransform, size: Vec2, at: Vec3) -> Option<(Vec2, bool)> {
    let ndc = camera.world_to_ndc(eye, at)?;
    // x = (ndc.x * 0.5 + 0.5) * width, y = (0.5 - ndc.y * 0.5) * height (the viewport's slots 0x14 and 0x18).
    let px = Vec2::new(
        (ndc.x * NDC_HALF + NDC_HALF) * size.x,
        (NDC_HALF - ndc.y * NDC_HALF) * size.y,
    );
    // 0x0063C0A0: onScreen is z >= 0 in the game's depth (0 at the near plane, no upper bound: a point past
    // the far plane counts). Bevy's depth is reversed and infinite, 1 at the near plane, so that is z <= 1.
    Some((px, ndc.z <= 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0086A500: 1.0 windowed, disabled or within 5 per cent; else the display's aspect over the back buffer's.
    #[test]
    fn the_pixel_aspect_is_the_displays_over_the_back_buffers() {
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), false, false), 1.0);
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), true, true), 1.0);
        assert_eq!(pixel_aspect((1920, 1080), (1920, 1080), true, false), 1.0);
        // 1280x1024 on a 1.25 panel against 1.2: within the band.
        assert_eq!(pixel_aspect((1280, 1024), (1200, 1000), true, false), 1.0);
        let stretched = pixel_aspect((1920, 1080), (1024, 768), true, false);
        assert!((stretched - (16.0 / 9.0) / (4.0 / 3.0)).abs() < 1e-4);
    }

    /// The built matrix takes the near plane to depth 0 and the far one to 1, and divides only the x term by the aspect and
    /// the factor (the angle is the vertical one).
    #[test]
    fn the_projection_is_right_handed_with_depth_zero_to_one() {
        let (fov, aspect, factor) = (60f32.to_radians(), 16.0 / 9.0, 1.25);
        let m = projection(fov, aspect, factor, AREA_NEAR, AREA_FAR);
        let near = m * Vec4::new(0.0, 0.0, -AREA_NEAR, 1.0);
        let far = m * Vec4::new(0.0, 0.0, -AREA_FAR, 1.0);
        assert!((near.z / near.w).abs() < 1e-5);
        assert!((far.z / far.w - 1.0).abs() < 1e-5);
        assert_eq!(near.w, AREA_NEAR);
        let top = m * Vec4::new(0.0, 10.0 * (fov / 2.0).tan(), -10.0, 1.0);
        assert!((top.y / top.w - 1.0).abs() < 1e-5);
        let right = m * Vec4::new(10.0 * (fov / 2.0).tan() * aspect * factor, 0.0, -10.0, 1.0);
        assert!((right.x / right.w - 1.0).abs() < 1e-5);
    }

    /// A pixel's near and far points project back onto that pixel, and the corner pixel's far point is on the far plane's
    /// edge; a zero plane is 0.1.
    #[test]
    fn the_pick_segment_runs_from_the_near_plane_to_the_far_one() {
        let (fov, aspect, factor) = (60f32.to_radians(), 16.0 / 9.0, 1.0);
        let m = projection(fov, aspect, factor, AREA_NEAR, AREA_FAR);
        for ndc in [Vec2::ZERO, Vec2::new(0.5, -0.25), Vec2::new(-1.0, 1.0)] {
            let (near, far) = camera_space(fov, aspect, factor, AREA_NEAR, AREA_FAR, ndc);
            assert!((near.z + AREA_NEAR).abs() < 1e-6 && (far.z + AREA_FAR).abs() < 1e-3);
            for p in [near, far] {
                let clip = m * p.extend(1.0);
                assert!((clip.x / clip.w - ndc.x).abs() < 1e-4 && (clip.y / clip.w - ndc.y).abs() < 1e-4);
            }
        }
        let (near, far) = camera_space(fov, aspect, factor, 0.0, 0.0, Vec2::ZERO);
        assert_eq!((near.z, far.z), (-0.1, -0.1));
    }
}
