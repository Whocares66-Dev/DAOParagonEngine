use super::clip::SceneClip;
use bevy::prelude::*;
use paragon_core::camera::NDC_HALF;
use paragon_core::rendering::scene_camera::plane;

/// The pixel-aspect factor of the area's camera (`D3DGraphicsDriver` +0x7368): 1.0 unless a stretched fullscreen mode
/// sets it (`pixel_aspect`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct PixelAspect(pub f32);

impl Default for PixelAspect {
    fn default() -> Self {
        Self(1.0)
    }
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
fn camera_space(half_tan: f32, aspect: f32, factor: f32, near: f32, far: f32, ndc: Vec2) -> (Vec3, Vec3) {
    let point = |d: f32| {
        let h = d * half_tan;
        Vec3::new(ndc.x * h * aspect * factor, ndc.y * h, -d)
    };
    (point(plane(near)), point(plane(far)))
}

/// The segment the game casts for the cursor at `at` (the window's logical pixels): `UnprojectScreenPoint` (0x00A262D0)
/// on the camera as it stands, from its near plane to its far one ([`SceneClip`]). The angle and the aspect are the
/// projection's own (Bevy's matrix, the angle and the aspect it was built from), so the camera's viewport (a
/// pillarbox's) is the aspect's.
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
    let (near, far) = camera_space(1.0 / cot, cot / wide, factor, planes.near, planes.far, ndc);
    let world = eye.affine();
    Some(Segment {
        from: world.transform_point3(near),
        to: world.transform_point3(far),
    })
}

/// The camera's projection (`ICameraInternal::ProjectToScreen` 0x00465BB0): the picture's pixel of a point in Bevy's
/// space, y down, the viewport's offset not added, and whether it is in front (clip z at or past the near plane, never
/// behind the camera; Bevy's reversed depth puts that at 0 < z <= 1). It does not say whether the pixel is inside the
/// picture. `size` is the picture's size in pixels. None only where the point has no projection at all (Bevy's NaN),
/// not for a point behind the camera, whose pixel is still given.
pub(crate) fn project_to_screen(camera: &Camera, eye: &GlobalTransform, size: Vec2, at: Vec3) -> Option<(Vec2, bool)> {
    let ndc = camera.world_to_ndc(eye, at)?;
    // x = (ndc.x * 0.5 + 0.5) * width, y = (0.5 - ndc.y * 0.5) * height, in double (0x00465C8F-0x00465CCB).
    let px = Vec2::new(
        ((f64::from(ndc.x) * f64::from(NDC_HALF) + f64::from(NDC_HALF)) * f64::from(size.x)) as f32,
        ((f64::from(NDC_HALF) - f64::from(ndc.y) * f64::from(NDC_HALF)) * f64::from(size.y)) as f32,
    );
    // 0x0063C0A0: onScreen is z >= 0 in the game's depth (0 at the near plane, no upper bound: a point past the far
    // plane counts), tested on the clip z before the divide by w (FLDZ / FCOMP at 0x00465C5A, the divide at
    // 0x00465C79), so a point behind the camera is never in front. Bevy's depth is reversed and infinite, near /
    // distance: 1 at the near plane, toward 0 far off and negative behind, so that is 0 < z <= 1.
    Some((px, ndc.z > 0.0 && ndc.z <= 1.0))
}

/// `World::IsObjectOnScreen` (0x007C4D20) for the host's own camera: the point `at` in Bevy's space (the object's place
/// +0x120, with the caller's offset added where it gives one, 0x007C4D61) is in front ([`project_to_screen`], the flag
/// tested at 0x007C4DD2) and its whole pixel (`ProjectToScreenInt` 0x00465700 truncates each axis toward zero) inside
/// the client rectangle of `size` from (0, 0), `margin` pixels in from each side (`Rect::ContainsPointWithMargin`
/// 0x0070A9B0 at 0x007C4E04). The explore camera's own asks go through core's `View::on_screen`, the same rule on its
/// own frame.
///
/// Left: the null-object check (0x007C4D31), since every caller here holds the place it asks about.
pub(crate) fn is_object_on_screen(
    camera: &Camera,
    eye: &GlobalTransform,
    size: Vec2,
    at: Vec3,
    margin: [f32; 2],
) -> bool {
    project_to_screen(camera, eye, size, at).is_some_and(|(pixel, front)| {
        front
            && paragon_core::camera::contains_point_with_margin(
                [0.0; 2],
                size.trunc().into(),
                pixel.trunc().into(),
                margin,
            )
    })
}
