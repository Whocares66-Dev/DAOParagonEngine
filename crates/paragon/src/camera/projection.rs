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
/// 0x005377C0). The near plane is core's, which the explore camera's on-screen test reads too.
use paragon_core::camera::AREA_NEAR;
use paragon_core::rendering::scene_camera::plane;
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

/// The scene camera's float +0x138 (`ICameraInternal::SetFloat138` 0x00465690, read back by `GetFloat138` 0x004656A0): 0 from
/// the camera's constructor (0x00465E71), then what `CClientExoApp::FrameUpdate` (0x005D7560) gives it each frame
/// ([`frame_update_split_blend`]). The sun's shadow maps read it (`ShadowMaps::UpdateSplits` 0x00453740, render/shadow.rs).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct SplitBlend(pub f32);

/// The part of `CClientExoApp::FrameUpdate` (0x005D7560) at 0x005D7729 to 0x005D776A, after the camera has its pose: the
/// scene camera's float is 0 in a cutscene or a conversation, 1 less the rig's eased zoom while the rig holds an orbit, and
/// left as it is otherwise (`paragon_core::rendering::scene_camera::frame_update_split_blend`). The rig holds an orbit while the explore
/// controller runs: `ApplyOrbit` (0x0076EFA0) starts it in the controller's update, which only explore and combat call
/// (`GameModeExplore::UpdateCamera` 0x0070B6C0), and every switch of mode clears the rig's behaviours
/// (`GameModeController::SwitchMode` 0x00641D30, its call of `ClearBehaviours` at 0x00641E7E).
pub fn frame_update_split_blend(
    game: Res<super::GameCamera>,
    world: Res<crate::scripting::ScriptWorld>,
    mut blend: ResMut<SplitBlend>,
) {
    let mode = world.0.game_mode_controller.mode();
    let orbit_zoom = (game.is_on() && mode.is_explore_or_combat()).then(|| game.rig.zoom());
    if let Some(value) = paragon_core::rendering::scene_camera::frame_update_split_blend(mode, orbit_zoom)
        && blend.0 != value
    {
        blend.0 = value;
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

use paragon_core::camera::NDC_HALF;

/// The camera's projection (`ICameraInternal::ProjectToScreen` 0x00465BB0): the picture's pixel of a point in Bevy's space,
/// y down, the viewport's offset not added, and whether it is in front (clip z at or past the near plane, never behind the
/// camera; Bevy's reversed depth puts that at 0 < z <= 1). It does not say whether the pixel is inside the picture. `size`
/// is the picture's size in pixels. None only where the point has no projection at all (Bevy's NaN), not for a point behind
/// the camera, whose pixel is still given.
pub(crate) fn project_to_screen(camera: &Camera, eye: &GlobalTransform, size: Vec2, at: Vec3) -> Option<(Vec2, bool)> {
    let ndc = camera.world_to_ndc(eye, at)?;
    // x = (ndc.x * 0.5 + 0.5) * width, y = (0.5 - ndc.y * 0.5) * height (the viewport's slots 0x14 and 0x18).
    let px = Vec2::new(
        (ndc.x * NDC_HALF + NDC_HALF) * size.x,
        (NDC_HALF - ndc.y * NDC_HALF) * size.y,
    );
    // 0x0063C0A0: onScreen is z >= 0 in the game's depth (0 at the near plane, no upper bound: a point past
    // the far plane counts), tested on the clip z before the divide by w (FLDZ / FCOMP at 0x00465C5A, the divide at
    // 0x00465C79), so a point behind the camera is never in front. Bevy's depth is reversed and infinite, near / distance:
    // 1 at the near plane, toward 0 far off and negative behind, so that is 0 < z <= 1.
    Some((px, ndc.z > 0.0 && ndc.z <= 1.0))
}

/// `World::IsObjectOnScreen` (0x007C4D20) for the host's own camera: the point `at` in Bevy's space (the object's place
/// +0x120, with the caller's offset added where it gives one, 0x007C4D61) is in front ([`project_to_screen`], the flag
/// tested at 0x007C4DD2) and its whole pixel (`ProjectToScreenInt` 0x00465700 truncates each axis toward zero) inside the
/// client rectangle of `size` from (0, 0), `margin` pixels in from each side (`Rect::ContainsPointWithMargin` 0x0070A9B0 at
/// 0x007C4E04). The explore camera's own asks go through core's `View::on_screen`, the same rule on its own frame.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a vertical field of view, radians.
    const BUILT_FOV: f32 = 1.2;
    /// Fixture: a viewport's aspect.
    const BUILT_ASPECT: f32 = 1.6;
    /// Fixture: the planes.
    const BUILT_NEAR: f32 = 0.5;
    const BUILT_FAR: f32 = 128.5;

    /// Fixture: the built matrix's element at `row`, `column` (column vectors).
    fn built(m: Mat4, row: usize, column: usize) -> f32 {
        m.col(column)[row]
    }

    /// `PerspectiveFovRH` (0x004D3A60 to 0x004D3AA7): m11 is the cotangent of half the angle, which is the whole vertical
    /// one; neither the aspect nor the factor nor the planes touch it.
    #[test]
    fn the_projections_m11_is_the_cotangent_of_half_the_vertical_angle() {
        let cot = 1.0 / (BUILT_FOV * 0.5).tan();
        assert_eq!(
            built(projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR), 1, 1),
            cot
        );
        assert_eq!(built(projection(BUILT_FOV, 2.0, 1.25, 1.0, 10.0), 1, 1), cot);
        // A quarter turn's half is 45 degrees: a cotangent of 1.
        let quarter = built(
            projection(std::f32::consts::FRAC_PI_2, 1.0, 1.0, BUILT_NEAR, BUILT_FAR),
            1,
            1,
        );
        assert!((quarter - 1.0).abs() < 1e-6);
        // A point at the top of the view lands on y = 1.
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR);
        let top = m * Vec4::new(0.0, 10.0 * (BUILT_FOV * 0.5).tan(), -10.0, 1.0);
        assert!((top.y / top.w - 1.0).abs() < 1e-5);
    }

    /// `PerspectiveFovRH` (0x004D3A9F): m00 is the cotangent over the aspect it is passed, which `BuildProjection`
    /// (0x00A25AF7) makes the viewport's aspect times the pixel-aspect factor.
    #[test]
    fn the_projections_m00_is_the_cotangent_over_the_aspect_times_the_factor() {
        let cot = 1.0 / (BUILT_FOV * 0.5).tan();
        assert_eq!(
            built(projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR), 0, 0),
            cot / BUILT_ASPECT
        );
        assert_eq!(built(projection(BUILT_FOV, 1.0, 1.0, BUILT_NEAR, BUILT_FAR), 0, 0), cot);
        // The factor multiplies the aspect: 1.5 x 2 is an aspect of 3.
        assert_eq!(
            built(projection(BUILT_FOV, 1.5, 2.0, BUILT_NEAR, BUILT_FAR), 0, 0),
            cot / 3.0
        );
        assert_eq!(
            projection(BUILT_FOV, 1.5, 2.0, BUILT_NEAR, BUILT_FAR),
            projection(BUILT_FOV, 3.0, 1.0, BUILT_NEAR, BUILT_FAR)
        );
        // A point at the right of the view lands on x = 1.
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.25, BUILT_NEAR, BUILT_FAR);
        let right = m * Vec4::new(10.0 * (BUILT_FOV * 0.5).tan() * BUILT_ASPECT * 1.25, 0.0, -10.0, 1.0);
        assert!((right.x / right.w - 1.0).abs() < 1e-5);
    }

    /// `BuildProjection` (0x00A25AF7 to 0x00A25B17): the matrix is `PerspectiveFovRH`'s for one aspect, the stored aspect
    /// times the factor rounded to a float, and is the matrix for that aspect with no factor at all.
    #[test]
    fn build_projection_passes_the_aspect_times_the_factor_as_one_aspect() {
        for (aspect, factor) in [(1.7, 1.3), (BUILT_ASPECT, 1.25), (1.0, 0.8), (2.4, 1.0)] {
            let product: f32 = aspect * factor;
            assert_eq!(
                projection(BUILT_FOV, aspect, factor, BUILT_NEAR, BUILT_FAR),
                projection(BUILT_FOV, product, 1.0, BUILT_NEAR, BUILT_FAR),
                "{aspect} x {factor}"
            );
            let cot = 1.0 / (BUILT_FOV * 0.5).tan();
            assert_eq!(
                built(projection(BUILT_FOV, aspect, factor, BUILT_NEAR, BUILT_FAR), 0, 0),
                cot / product
            );
        }
    }

    /// `BuildProjection` (0x00A25AF7): the factor multiplies the aspect and nothing else, so only m00 changes under it;
    /// the angle's m11 and the planes' m22, m23 and m32 are the same.
    #[test]
    fn build_projection_applies_the_factor_to_m00_alone() {
        let plain = projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR);
        let stretched = projection(BUILT_FOV, BUILT_ASPECT, 1.25, BUILT_NEAR, BUILT_FAR);
        assert!((built(stretched, 0, 0) - built(plain, 0, 0) / 1.25).abs() < 1e-6);
        for row in 0..4 {
            for column in 0..4 {
                if (row, column) != (0, 0) {
                    assert_eq!(
                        built(stretched, row, column),
                        built(plain, row, column),
                        "{row}, {column}"
                    );
                }
            }
        }
    }

    /// `BuildProjection` (0x00A25ADD to 0x00A25AF3): the near plane (+0x130) and the far one (+0x134) go to
    /// `PerspectiveFovRH` in their own places, so the near plane is depth 0 and the far one depth 1, never the reverse.
    #[test]
    fn build_projection_passes_the_near_and_far_planes_in_their_places() {
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, 2.0, 10.0);
        assert_eq!(built(m, 2, 2), 10.0 / (2.0 - 10.0));
        assert_eq!(built(m, 2, 3), 2.0 * 10.0 / (2.0 - 10.0));
        let near = m * Vec4::new(0.0, 0.0, -2.0, 1.0);
        let far = m * Vec4::new(0.0, 0.0, -10.0, 1.0);
        assert!((near.z / near.w).abs() < 1e-6);
        assert!((far.z / far.w - 1.0).abs() < 1e-6);
        assert_ne!(m, projection(BUILT_FOV, BUILT_ASPECT, 1.0, 10.0, 2.0));
    }

    /// `PerspectiveFovRH` (0x004D3AB6 to 0x004D3ABC): m22 is far / (near - far), which with m23 takes the near plane to
    /// depth 0 and the far one to 1.
    #[test]
    fn the_projections_m22_is_the_far_plane_over_near_less_far() {
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR);
        assert_eq!(built(m, 2, 2), BUILT_FAR / (BUILT_NEAR - BUILT_FAR));
        assert_eq!(built(projection(BUILT_FOV, BUILT_ASPECT, 1.0, 1.0, 5.0), 2, 2), -1.25);
        let near = m * Vec4::new(0.0, 0.0, -BUILT_NEAR, 1.0);
        let far = m * Vec4::new(0.0, 0.0, -BUILT_FAR, 1.0);
        assert!((near.z / near.w).abs() < 1e-5);
        assert!((far.z / far.w - 1.0).abs() < 1e-5);
        // The area's own planes.
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, AREA_NEAR, AREA_FAR);
        assert_eq!(built(m, 2, 2), AREA_FAR / (AREA_NEAR - AREA_FAR));
    }

    /// `PerspectiveFovRH` (0x004D3AC8 to 0x004D3ACC): the element at row 2, column 3 is near x far / (near - far).
    #[test]
    fn the_projections_m23_is_near_times_far_over_near_less_far() {
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR);
        assert_eq!(built(m, 2, 3), BUILT_NEAR * BUILT_FAR / (BUILT_NEAR - BUILT_FAR));
        assert_eq!(built(projection(BUILT_FOV, BUILT_ASPECT, 1.0, 1.0, 5.0), 2, 3), -1.25);
        assert_eq!(built(projection(BUILT_FOV, BUILT_ASPECT, 1.0, 2.0, 6.0), 2, 3), -3.0);
    }

    /// `PerspectiveFovRH` (0x004D3ABF to 0x004D3AC5, the float at 0x00AE2E00): the element at row 3, column 2 is -1, so
    /// the clip w is the distance ahead, down -z.
    #[test]
    fn the_projections_m32_is_minus_one() {
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.25, BUILT_NEAR, BUILT_FAR);
        assert_eq!(built(m, 3, 2), -1.0);
        assert_eq!((m * Vec4::new(3.0, -4.0, -7.0, 1.0)).w, 7.0);
        assert_eq!((m * Vec4::new(0.0, 0.0, -BUILT_NEAR, 1.0)).w, BUILT_NEAR);
    }

    /// `PerspectiveFovRH` (the 0x40-byte memset, 0x004D3A86 to 0x004D3A91): the five elements it writes aside, the matrix
    /// is zeros, the last one (row 3, column 3) included.
    #[test]
    fn the_projections_other_elements_are_zero() {
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.25, BUILT_NEAR, BUILT_FAR);
        let written = [(0, 0), (1, 1), (2, 2), (2, 3), (3, 2)];
        for row in 0..4 {
            for column in 0..4 {
                if written.contains(&(row, column)) {
                    assert_ne!(built(m, row, column), 0.0, "{row}, {column}");
                } else {
                    assert_eq!(built(m, row, column), 0.0, "{row}, {column}");
                }
            }
        }
    }

    /// The area camera's far plane is the one its creation sets (0x0040AE60: the float at 0x00ADEEAC through
    /// `SceneCamera::SetNearFar` 0x00537780): 4000.
    #[test]
    fn the_area_cameras_far_plane_is_4000() {
        assert_eq!(AREA_FAR, 4000.0);
    }

    /// Before any other is stored, the scene clip is the creation's (0x0040AE60): the area's near and far planes.
    #[test]
    fn the_scene_clip_is_the_areas_until_another_is_stored() {
        assert_eq!(
            SceneClip::default(),
            SceneClip {
                near: AREA_NEAR,
                far: AREA_FAR
            }
        );
    }

    /// `SceneCamera::GetFar` (0x005377C0), forwarding to `ICameraInternal::GetFar` (0x00465760), gives back the stored far
    /// plane as it is, no clamp and no default: the area's until one is set, then exactly the one set, a zero included.
    /// The scene camera's projection is given that value.
    #[test]
    fn the_far_plane_read_back_is_the_one_stored() {
        let mut app = App::new();
        app.init_resource::<SceneClip>().add_systems(Update, apply_clip);
        let camera = app
            .world_mut()
            .spawn((
                Projection::Perspective(PerspectiveProjection::default()),
                crate::render::render_path::PathCamera,
            ))
            .id();
        let far = |app: &mut App| {
            app.update();
            match app.world().get::<Projection>(camera) {
                Some(Projection::Perspective(p)) => p.far,
                _ => panic!("the camera is a perspective one"),
            }
        };
        assert_eq!(far(&mut app), AREA_FAR);
        for stored in [250.0, 12345.5, 0.0] {
            app.world_mut().resource_mut::<SceneClip>().far = stored;
            assert_eq!(app.world().resource::<SceneClip>().far, stored);
            assert_eq!(far(&mut app), stored);
        }
    }

    fn blend_app(mode: paragon_core::gui::GameMode, on: bool, zoom: f32) -> App {
        let mut app = App::new();
        app.init_resource::<crate::camera::GameCamera>()
            .init_resource::<crate::scripting::ScriptWorld>()
            .init_resource::<SplitBlend>()
            .add_systems(Update, frame_update_split_blend);
        set(&mut app, mode, on, zoom);
        app
    }

    fn set(app: &mut App, mode: paragon_core::gui::GameMode, on: bool, zoom: f32) {
        app.world_mut()
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(mode);
        let mut game = app.world_mut().resource_mut::<crate::camera::GameCamera>();
        game.set_on(on);
        game.rig.clear_behaviours();
        game.rig.set_zoom((zoom + 1.0) / 2.0);
    }

    fn blend(app: &mut App) -> f32 {
        app.update();
        app.world().resource::<SplitBlend>().0
    }

    /// `FrameUpdate` (0x005D774C): while the explore camera orbits, the scene camera's float is 1 less the rig's eased zoom
    /// (+0x24, 0 tactical to 1 close), in explore and in combat: 1 in the tactical view, 0 in the close one.
    #[test]
    fn the_orbiting_camera_is_given_one_less_its_zoom() {
        use paragon_core::gui::GameMode;
        for mode in [GameMode::Explore, GameMode::Combat] {
            // The controller's zoom runs -1 to 1; the rig's is (zoom + 1) / 2.
            let mut app = blend_app(mode, true, -1.0);
            assert_eq!(blend(&mut app), 1.0);
            set(&mut app, mode, true, 1.0);
            assert_eq!(blend(&mut app), 0.0);
            set(&mut app, mode, true, -0.5);
            assert_eq!(blend(&mut app), 0.75);
        }
    }

    /// `FrameUpdate` (0x005D7730, 0x005D773C): a cutscene or a conversation sets the float to 0 whatever it was.
    #[test]
    fn a_cutscene_or_a_conversation_zeroes_the_cameras_float() {
        use paragon_core::gui::GameMode;
        for mode in [GameMode::Cutscene, GameMode::Dialog] {
            let mut app = blend_app(GameMode::Explore, true, -1.0);
            assert_eq!(blend(&mut app), 1.0);
            set(&mut app, mode, true, -1.0);
            assert_eq!(blend(&mut app), 0.0, "{mode:?}");
        }
    }

    /// `FrameUpdate` (0x005D774A): with no orbit on the rig, outside a cutscene and a conversation, the camera's slot 0x24 is
    /// not called and the float stays what the last call left. A mode the explore controller does not run in has no orbit
    /// (`SwitchMode` 0x00641E7E clears the rig's behaviours), nor has the free camera.
    #[test]
    fn the_camera_keeps_its_float_with_no_orbit() {
        use paragon_core::gui::GameMode;
        let mut app = blend_app(GameMode::Explore, true, -1.0);
        assert_eq!(blend(&mut app), 1.0);
        // A screen over the game: the zoom changes under it, the float does not.
        set(&mut app, GameMode::Gui, true, 1.0);
        assert_eq!(blend(&mut app), 1.0);
        set(&mut app, GameMode::PartyPicker, true, 0.0);
        assert_eq!(blend(&mut app), 1.0);
        // The free camera in explore: no controller, no orbit.
        set(&mut app, GameMode::Explore, false, 1.0);
        assert_eq!(blend(&mut app), 1.0);
        // The constructor's 0 (0x00465E71) stands until an orbit or a scene sets it.
        let mut fresh = blend_app(GameMode::Explore, false, -1.0);
        assert_eq!(blend(&mut fresh), 0.0);
    }

    /// `ICameraInternal::SetFloat138` (0x00465690): the camera's float +0x138 takes the value given exactly, between the
    /// ends as well, with no rounding or clamp.
    #[test]
    fn the_cameras_float_takes_the_value_given() {
        use paragon_core::gui::GameMode;
        // The rig's zoom (-0.75 + 1) / 2 = 0.125, so the frame gives 0.875.
        let mut app = blend_app(GameMode::Explore, true, -0.75);
        assert_eq!(blend(&mut app), 0.875);
        // (0.25 + 1) / 2 = 0.625: 0.375.
        set(&mut app, GameMode::Explore, true, 0.25);
        assert_eq!(blend(&mut app), 0.375);
    }

    /// `ICameraInternal::SetFloat138` (0x00465690): each set replaces the last, whether larger or smaller, and nothing of
    /// an earlier value is kept.
    #[test]
    fn each_set_of_the_cameras_float_replaces_the_last() {
        use paragon_core::gui::GameMode;
        let mut app = blend_app(GameMode::Explore, true, 0.5);
        assert_eq!(blend(&mut app), 0.25);
        set(&mut app, GameMode::Explore, true, -0.5);
        assert_eq!(blend(&mut app), 0.75);
        set(&mut app, GameMode::Explore, true, 0.5);
        assert_eq!(blend(&mut app), 0.25);
        // A conversation's 0 replaces it too, and the next orbit's value replaces the 0.
        set(&mut app, GameMode::Dialog, true, 0.5);
        assert_eq!(blend(&mut app), 0.0);
        set(&mut app, GameMode::Explore, true, -0.5);
        assert_eq!(blend(&mut app), 0.75);
    }

    /// Fixture: the planes the pick's tests cast between.
    const PICK_PLANES: SceneClip = SceneClip {
        near: BUILT_NEAR,
        far: BUILT_FAR,
    };

    /// Fixture: [`screen_camera`] with a target of [`SCREEN`] pixels at a scale of 1, so a pixel has a place in its viewport.
    fn pick_camera() -> (Camera, GlobalTransform) {
        let (mut camera, eye) = screen_camera();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: SCREEN.as_uvec2(),
            scale_factor: 1.0,
        });
        (camera, eye)
    }

    /// Fixture: the segment `UnprojectScreenPoint` gives for `pixel`, from a camera at the origin looking down -z.
    fn unprojected(pixel: Vec2, factor: f32, planes: SceneClip) -> Segment {
        let (camera, eye) = pick_camera();
        cursor_segment(&camera, &eye, pixel, factor, planes).expect("the pixel is in the viewport")
    }

    /// Fixture: `a` is `b` to within a ten-thousandth of `b`'s size (of 1 for a short `b`).
    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() <= 1e-4 * b.length().max(1.0)
    }

    /// Fixture: the tangent of half [`screen_camera`]'s vertical angle.
    fn pick_half() -> f32 {
        (SCREEN_FOV * 0.5).tan()
    }

    /// `UnprojectScreenPoint` (0x00A2632C to 0x00A26355): the pixel's x is 2 * (x / width - 0.5), so the viewport's left
    /// edge is -1, its centre 0 and its right edge 1, times the point's half width.
    #[test]
    fn unproject_maps_the_pixels_x_across_the_width_to_minus_one_to_one() {
        let wide = BUILT_NEAR * pick_half() * SCREEN.x / SCREEN.y;
        let x = |px: f32| unprojected(Vec2::new(px, 300.0), 1.0, PICK_PLANES).from.x;
        assert!((x(0.0) + wide).abs() < 1e-5);
        assert!(x(400.0).abs() < 1e-6);
        assert!((x(800.0) - wide).abs() < 1e-5);
        assert!((x(600.0) - wide * 0.5).abs() < 1e-5);
        assert!((x(200.0) + wide * 0.5).abs() < 1e-5);
    }

    /// `UnprojectScreenPoint` (0x00A262EA to 0x00A26328): the pixel's y is 2 * ((1 - y / height) - 0.5), flipped: the
    /// viewport's top is +1, its centre 0 and its bottom -1, times the point's half height.
    #[test]
    fn unproject_maps_the_pixels_y_down_the_height_to_one_to_minus_one() {
        let high = BUILT_NEAR * pick_half();
        let y = |py: f32| unprojected(Vec2::new(400.0, py), 1.0, PICK_PLANES).from.y;
        assert!((y(0.0) - high).abs() < 1e-5);
        assert!(y(300.0).abs() < 1e-6);
        assert!((y(600.0) + high).abs() < 1e-5);
        assert!((y(150.0) - high * 0.5).abs() < 1e-5);
        assert!((y(450.0) + high * 0.5).abs() < 1e-5);
    }

    /// `UnprojectScreenPoint` (FCHS at 0x00A263F0 and 0x00A26463): in the camera's space the near point's z is minus the
    /// near distance and the far point's minus the far one, whatever the pixel.
    #[test]
    fn unproject_puts_the_points_at_minus_the_near_and_minus_the_far() {
        for pixel in [Vec2::new(400.0, 300.0), Vec2::new(0.0, 0.0), Vec2::new(650.0, 420.0)] {
            let cast = unprojected(pixel, 1.0, PICK_PLANES);
            assert_eq!(cast.from.z, -BUILT_NEAR);
            assert_eq!(cast.to.z, -BUILT_FAR);
        }
        let area = unprojected(Vec2::new(100.0, 500.0), 1.0, SceneClip::default());
        assert_eq!(area.from.z, -AREA_NEAR);
        assert_eq!(area.to.z, -AREA_FAR);
    }

    /// `UnprojectScreenPoint` (0x00A26399 to 0x00A263ED, 0x00A263F5 to 0x00A26460): a point's y is the pixel's y times
    /// its plane's distance times the tangent of half the stored angle, the whole vertical one.
    #[test]
    fn unproject_scales_y_by_the_distance_times_the_tangent_of_half_the_angle() {
        let top = unprojected(Vec2::new(400.0, 0.0), 1.0, PICK_PLANES);
        assert!((top.from.y - BUILT_NEAR * pick_half()).abs() < 1e-5);
        assert!((top.to.y - BUILT_FAR * pick_half()).abs() < 1e-2);
        // The factor is the aspect's alone: y is the same under it.
        let stretched = unprojected(Vec2::new(400.0, 0.0), 1.25, PICK_PLANES);
        assert_eq!(stretched.from.y, top.from.y);
        assert_eq!(stretched.to.y, top.to.y);
    }

    /// `UnprojectScreenPoint` (0x00A263C5 to 0x00A263E7, 0x00A26438 to 0x00A2645A): a point's x is the pixel's x times the
    /// distance times the tangent, times the aspect (+0x144) and the aspect-correction factor (`GetAspectCorrection`
    /// 0x00A25AA0): the factor widens x and touches neither y nor z.
    #[test]
    fn unproject_scales_x_by_the_aspect_and_the_correction_factor() {
        let aspect = SCREEN.x / SCREEN.y;
        let corner = Vec2::new(800.0, 0.0);
        let plain = unprojected(corner, 1.0, PICK_PLANES);
        assert!((plain.from.x - BUILT_NEAR * pick_half() * aspect).abs() < 1e-5);
        assert!((plain.to.x - BUILT_FAR * pick_half() * aspect).abs() < 1e-2);
        let stretched = unprojected(corner, 1.25, PICK_PLANES);
        assert!((stretched.from.x - plain.from.x * 1.25).abs() < 1e-5);
        assert!((stretched.to.x - plain.to.x * 1.25).abs() < 1e-2);
        assert_eq!((stretched.from.y, stretched.from.z), (plain.from.y, plain.from.z));
        assert_eq!((stretched.to.y, stretched.to.z), (plain.to.y, plain.to.z));
    }

    /// `GetAspectCorrection` (0x00A25AA0) on the area camera (+0x148 set): the factor is the driver's as
    /// `UpdateAspectCorrection` (0x0086A500) left it, unchanged: 1.0 in a window (the resource's start), and the
    /// stretched mode's display over back-buffer ratio otherwise, which the pick's x is then widened by.
    #[test]
    fn get_aspect_correction_on_the_area_camera_is_the_drivers_factor() {
        assert_eq!(PixelAspect::default().0, 1.0);
        let windowed = paragon_core::rendering::scene_camera::pixel_aspect((1920, 1080), (1024, 768), false, false);
        assert_eq!(windowed, PixelAspect::default().0);
        let stretched = PixelAspect(paragon_core::rendering::scene_camera::pixel_aspect(
            (1000, 1000),
            (1000, 1250),
            true,
            false,
        ));
        assert_eq!(stretched.0, 1.25);
        let corner = Vec2::new(800.0, 0.0);
        let plain = unprojected(corner, PixelAspect::default().0, PICK_PLANES);
        let wide = unprojected(corner, stretched.0, PICK_PLANES);
        assert!((wide.from.x - plain.from.x * 1.25).abs() < 1e-5);
        assert_eq!(wide.from.y, plain.from.y);
    }

    /// `GetAspectCorrection` (JZ at 0x00A25AA8, FLD1 at 0x00A25AC3): a camera with the flag clear has a factor of exactly
    /// 1, so its projection is that of its aspect alone, whatever the driver holds: m00 is the cotangent over the aspect.
    #[test]
    fn get_aspect_correction_without_the_flag_is_one() {
        let cot = 1.0 / (BUILT_FOV * 0.5).tan();
        let m = projection(BUILT_FOV, BUILT_ASPECT, 1.0, BUILT_NEAR, BUILT_FAR);
        assert_eq!(built(m, 0, 0), cot / BUILT_ASPECT);
        let x = unprojected(Vec2::new(800.0, 0.0), 1.0, PICK_PLANES).from.x;
        assert!((x - BUILT_NEAR * pick_half() * SCREEN.x / SCREEN.y).abs() < 1e-5);
    }

    /// `SceneCamera::ScreenPointToRay` (0x00537870) hands the pixel to `UnprojectScreenPoint` as given: the picture's
    /// centre lies on the camera's axis, at minus the near and minus the far plane.
    #[test]
    fn screen_point_to_ray_casts_the_centre_pixel_down_the_axis() {
        let centre = unprojected(SCREEN * 0.5, 1.0, PICK_PLANES);
        assert!(close(centre.from, Vec3::new(0.0, 0.0, -BUILT_NEAR)));
        assert!(close(centre.to, Vec3::new(0.0, 0.0, -BUILT_FAR)));
    }

    /// `SceneCamera::ScreenPointToRay` (0x00537870) casts between the planes the camera holds now: a new far moves only the
    /// far point, a new near only the near one.
    #[test]
    fn screen_point_to_ray_casts_between_the_planes_stored_now() {
        let pixel = Vec2::new(650.0, 120.0);
        let first = unprojected(pixel, 1.0, PICK_PLANES);
        let far = unprojected(
            pixel,
            1.0,
            SceneClip {
                far: 250.0,
                ..PICK_PLANES
            },
        );
        assert_eq!(far.from, first.from);
        assert_eq!(far.to.z, -250.0);
        let near = unprojected(
            pixel,
            1.0,
            SceneClip {
                near: 2.0,
                ..PICK_PLANES
            },
        );
        assert_eq!(near.to, first.to);
        assert_eq!(near.from.z, -2.0);
    }

    /// `UnprojectScreenPoint` (0x00A26359 to 0x00A26395, the float at 0x00AE7BD8): a near distance of exactly 0 is 0.1 and
    /// so is a far one of exactly 0, each on its own; any other distance is the one stored.
    #[test]
    fn unproject_takes_a_zero_plane_as_a_tenth() {
        let top = Vec2::new(400.0, 0.0);
        let planes = |near: f32, far: f32| unprojected(top, 1.0, SceneClip { near, far });
        let both = planes(0.0, 0.0);
        assert_eq!((both.from.z, both.to.z), (-0.1, -0.1));
        assert!((both.from.y - 0.1 * pick_half()).abs() < 1e-6);
        assert_eq!(both.from, both.to);
        let near_only = planes(0.0, BUILT_FAR);
        assert_eq!((near_only.from.z, near_only.to.z), (-0.1, -BUILT_FAR));
        let far_only = planes(BUILT_NEAR, 0.0);
        assert_eq!((far_only.from.z, far_only.to.z), (-BUILT_NEAR, -0.1));
        // Only an exact zero: a small distance stands.
        let small = planes(0.01, 0.05);
        assert_eq!((small.from.z, small.to.z), (-0.01, -0.05));
    }

    /// `UnprojectScreenPoint` (0x00A26468 to 0x00A264B3, 0x00A264B6 to 0x00A2650E): each point leaves as a position (w 1)
    /// through the camera's world matrix (+0xC0, `MultiplyVector4` 0x004D3730), its rotation and its translation both.
    #[test]
    fn unproject_gives_both_points_in_the_world() {
        let (camera, _) = pick_camera();
        let pixel = Vec2::new(650.0, 120.0);
        let local = unprojected(pixel, 1.0, PICK_PLANES);
        // Moved only: the points move with the eye.
        let moved = GlobalTransform::from(Transform::from_xyz(10.0, -20.0, 30.0));
        let cast = cursor_segment(&camera, &moved, pixel, 1.0, PICK_PLANES).unwrap();
        assert!(close(cast.from, local.from + Vec3::new(10.0, -20.0, 30.0)));
        assert!(close(cast.to, local.to + Vec3::new(10.0, -20.0, 30.0)));
        // Turned a quarter about y and moved: the camera's -z is the world's -x, its x the world's -z.
        let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let at = Vec3::new(3.0, 4.0, 5.0);
        let turned = GlobalTransform::from(Transform::from_translation(at).with_rotation(turn));
        let cast = cursor_segment(&camera, &turned, pixel, 1.0, PICK_PLANES).unwrap();
        let world = |p: Vec3| Vec3::new(p.z, p.y, -p.x) + at;
        assert!(close(cast.from, world(local.from)));
        assert!(close(cast.to, world(local.to)));
        // The centre pixel's near point is the near distance ahead of the eye.
        let centre = cursor_segment(&camera, &turned, Vec2::new(400.0, 300.0), 1.0, PICK_PLANES).unwrap();
        assert!(close(centre.from, at + Vec3::new(-BUILT_NEAR, 0.0, 0.0)));
    }

    /// `UnprojectScreenPoint`: the far point is the near one scaled from the eye by far over near (the same pixel pair and
    /// tangent times each distance, 0x00A263B7 and 0x00A26419), so the segment lies on the pixel's ray from the eye; the
    /// centre pixel's is the camera's forward axis.
    #[test]
    fn unproject_casts_along_the_pixels_ray_from_the_eye() {
        for pixel in [Vec2::new(0.0, 0.0), Vec2::new(650.0, 120.0), Vec2::new(90.0, 555.0)] {
            let cast = unprojected(pixel, 1.25, PICK_PLANES);
            assert!(close(cast.to, cast.from * (BUILT_FAR / BUILT_NEAR)));
        }
        let centre = unprojected(Vec2::new(400.0, 300.0), 1.0, PICK_PLANES);
        assert!(close(centre.from, Vec3::new(0.0, 0.0, -BUILT_NEAR)));
        assert!(close(centre.to, Vec3::new(0.0, 0.0, -BUILT_FAR)));
        let ray = centre.ray().expect("the segment has a length");
        assert!(close(*ray.direction, Vec3::NEG_Z));
    }

    /// `UnprojectScreenPoint` against `BuildProjection` (0x00A25AD0): a pixel's near and far points, through the game's
    /// projection of the same angle, aspect, factor and planes, land back on that pixel, at depth 0 and depth 1.
    #[test]
    fn unprojected_points_project_back_onto_their_pixel() {
        let factor = 1.25;
        let m = projection(SCREEN_FOV, SCREEN.x / SCREEN.y, factor, BUILT_NEAR, BUILT_FAR);
        for pixel in [Vec2::new(400.0, 300.0), Vec2::new(600.0, 375.0), Vec2::new(0.0, 0.0)] {
            let ndc = Vec2::new(pixel.x / SCREEN.x * 2.0 - 1.0, 1.0 - pixel.y / SCREEN.y * 2.0);
            let cast = unprojected(pixel, factor, PICK_PLANES);
            for (p, depth) in [(cast.from, 0.0), (cast.to, 1.0)] {
                let clip = m * p.extend(1.0);
                assert!((clip.x / clip.w - ndc.x).abs() < 1e-4, "{pixel}");
                assert!((clip.y / clip.w - ndc.y).abs() < 1e-4, "{pixel}");
                assert!((clip.z / clip.w - depth).abs() < 1e-4, "{pixel}");
            }
        }
    }

    /// Fixture: `IsObjectOnScreen`'s client, pixels.
    const SCREEN: Vec2 = Vec2::new(800.0, 600.0);
    /// Fixture: the camera's vertical field of view, radians.
    const SCREEN_FOV: f32 = 1.0;
    /// Fixture: no margins, as most of the exe's callers ask.
    const NO_MARGIN: [f32; 2] = [0.0; 2];

    /// Fixture: Bevy's camera as the game's is set up (reversed, infinite, the area's near plane), at the origin looking
    /// down -z, y up.
    fn screen_camera() -> (Camera, GlobalTransform) {
        let mut camera = Camera::default();
        #[allow(deprecated)] // Bevy's own camera projection: reversed, infinite.
        let clip_from_view = Mat4::perspective_infinite_reverse_rh(SCREEN_FOV, SCREEN.x / SCREEN.y, AREA_NEAR);
        camera.computed.clip_from_view = clip_from_view;
        (camera, GlobalTransform::IDENTITY)
    }

    /// Fixture: the point `d` metres ahead of [`screen_camera`] drawn at the pixel `pixel` (y down).
    fn at_pixel(pixel: Vec2, d: f32) -> Vec3 {
        let t = (SCREEN_FOV / 2.0).tan();
        Vec3::new(
            (pixel.x / SCREEN.x * 2.0 - 1.0) * d * t * SCREEN.x / SCREEN.y,
            (1.0 - pixel.y / SCREEN.y * 2.0) * d * t,
            -d,
        )
    }

    fn seen(at: Vec3, margin: [f32; 2]) -> bool {
        let (camera, eye) = screen_camera();
        is_object_on_screen(&camera, &eye, SCREEN, at, margin)
    }

    /// `IsObjectOnScreen` (0x007C4D20): with no offset the point tested is the place itself (JZ at 0x007C4D57), so a place
    /// just below the client is off it; with an offset it is the place plus the offset (ADDPS at 0x007C4D61), so the same
    /// place with a metre up added is on.
    #[test]
    fn is_object_on_screen_tests_the_place_itself() {
        let place = at_pixel(Vec2::new(400.0, 600.25), 10.0);
        assert!(!seen(place, NO_MARGIN));
        assert!(seen(place + Vec3::Y, NO_MARGIN));
    }

    /// 0x007C4D20: a point behind the camera is never on the screen, though its mirrored pixel is inside the client (the
    /// in-front flag is the clip z before the divide, `ProjectToScreen` 0x00465C5A; clear, it returns false at 0x007C4DD2).
    #[test]
    fn is_object_on_screen_is_false_behind_the_camera() {
        let ahead = at_pixel(Vec2::new(300.0, 200.0), 5.0);
        assert!(seen(ahead, NO_MARGIN));
        assert!(!seen(-ahead, NO_MARGIN));
        assert!(!seen(Vec3::new(0.0, 0.0, 5.0), NO_MARGIN));
    }

    /// 0x007C4D20: in front counts from the near plane: the centre on the near plane itself is on the screen (clip z 0,
    /// 0x00465C62), a point ahead of the eye but nearer than it is not.
    #[test]
    fn is_object_on_screen_counts_from_the_near_plane() {
        assert!(seen(Vec3::new(0.0, 0.0, -AREA_NEAR), NO_MARGIN));
        assert!(!seen(Vec3::new(0.0, 0.0, -AREA_NEAR / 2.0), NO_MARGIN));
    }

    /// 0x007C4D20: no far bound (the flag at 0x00465C5A has none): a point past the far plane whose pixel is inside is on
    /// the screen.
    #[test]
    fn is_object_on_screen_has_no_far_bound() {
        assert!(seen(at_pixel(Vec2::new(400.0, 300.0), AREA_FAR * 10.0), NO_MARGIN));
    }

    /// 0x007C4D20: the pixel is truncated toward zero (`ProjectToScreenInt` 0x00465700, `_ftol2_sse` 0x008E34F0): a quarter
    /// pixel left of or above the client is pixel 0 and on it; a pixel and a quarter off is not.
    #[test]
    fn is_object_on_screen_truncates_the_pixel_toward_zero() {
        assert!(seen(at_pixel(Vec2::new(-0.25, 300.0), 10.0), NO_MARGIN));
        assert!(seen(at_pixel(Vec2::new(400.0, -0.25), 10.0), NO_MARGIN));
        assert!(!seen(at_pixel(Vec2::new(-1.25, 300.0), 10.0), NO_MARGIN));
        assert!(!seen(at_pixel(Vec2::new(400.0, -1.25), 10.0), NO_MARGIN));
    }

    /// 0x007C4D20 (`Rect::ContainsPointWithMargin` 0x0070A9B0 at 0x007C4E04, on the client from (0, 0)): the whole pixel
    /// from the margin on, up to short of the size less it, each axis with its own margin, y down from the top.
    #[test]
    fn is_object_on_screen_keeps_the_margins_off_each_side() {
        let margin = [10.0, 20.0];
        assert!(seen(at_pixel(Vec2::new(10.25, 300.0), 10.0), margin));
        assert!(!seen(at_pixel(Vec2::new(9.75, 300.0), 10.0), margin));
        assert!(seen(at_pixel(Vec2::new(789.75, 300.0), 10.0), margin));
        assert!(!seen(at_pixel(Vec2::new(790.25, 300.0), 10.0), margin));
        assert!(seen(at_pixel(Vec2::new(400.0, 20.25), 10.0), margin));
        assert!(!seen(at_pixel(Vec2::new(400.0, 19.75), 10.0), margin));
        assert!(seen(at_pixel(Vec2::new(400.0, 579.75), 10.0), margin));
        assert!(!seen(at_pixel(Vec2::new(400.0, 580.25), 10.0), margin));
    }

    /// 0x007C4D20 as `SetCatchUp` and the target candidates ask it (no offset, no margins: 0x007604DF, 0x0070BFF0,
    /// 0x0070EF77, 0x0070EFFD): the whole client, its left and top pixels in, its right and bottom edges out.
    #[test]
    fn is_object_on_screen_without_margins_is_the_whole_client() {
        assert!(seen(at_pixel(Vec2::new(0.25, 0.25), 10.0), NO_MARGIN));
        assert!(seen(at_pixel(Vec2::new(799.75, 599.75), 10.0), NO_MARGIN));
        assert!(!seen(at_pixel(Vec2::new(800.25, 300.0), 10.0), NO_MARGIN));
        assert!(!seen(at_pixel(Vec2::new(400.0, 600.25), 10.0), NO_MARGIN));
    }

    /// Fixture: the scene camera with Bevy's default perspective, and [`apply_clip`] run each update.
    fn clip_app() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<SceneClip>().add_systems(Update, apply_clip);
        let camera = app
            .world_mut()
            .spawn((
                crate::render::render_path::PathCamera,
                Projection::Perspective(PerspectiveProjection::default()),
            ))
            .id();
        (app, camera)
    }

    /// `ICameraInternal::SetNearFar` (0x00465670, both planes in one call) through `SceneClip`.
    fn set_near_far(app: &mut App, near: f32, far: f32) {
        *app.world_mut().resource_mut::<SceneClip>() = SceneClip { near, far };
    }

    fn planes(app: &App, camera: Entity) -> (f32, f32) {
        match app.world().get::<Projection>(camera) {
            Some(Projection::Perspective(p)) => (p.near, p.far),
            _ => panic!("the scene camera's projection is perspective"),
        }
    }

    /// 0x00465670 (FLD [ESP+4], FSTP [ECX+0x130]): the near plane is the first argument as given, unclamped, even 0 or one
    /// past the far plane.
    #[test]
    fn set_near_far_takes_the_near_plane_as_given() {
        let (mut app, camera) = clip_app();
        for near in [0.25, 0.0, 5000.0] {
            set_near_far(&mut app, near, 4000.0);
            app.update();
            assert_eq!(planes(&app, camera).0, near);
        }
    }

    /// 0x00465670 (FLD [ESP+8], FSTP [ECX+0x134]): the far plane is the second argument as given, unclamped, even 0 or one
    /// nearer than the near plane.
    #[test]
    fn set_near_far_takes_the_far_plane_as_given() {
        let (mut app, camera) = clip_app();
        for far in [100.0, 0.0, 0.1] {
            set_near_far(&mut app, 1.0, far);
            app.update();
            assert_eq!(planes(&app, camera), (1.0, far));
        }
    }

    /// 0x00465674 (MOV byte [ECX+0x30], 1): every call marks the projection dirty, so the camera is rebuilt with the planes
    /// set, from the area's at the start, and again on a call with the same planes as the last.
    #[test]
    fn set_near_far_marks_the_projection_to_be_rebuilt() {
        let (mut app, camera) = clip_app();
        app.update();
        assert_eq!(planes(&app, camera), (AREA_NEAR, AREA_FAR));
        set_near_far(&mut app, 0.25, 4000.0);
        app.update();
        assert_eq!(planes(&app, camera), (0.25, 4000.0));
        // The projection changed behind the planes' back: a call with the same planes still rebuilds it.
        if let Some(mut projection) = app.world_mut().get_mut::<Projection>(camera)
            && let Projection::Perspective(p) = projection.as_mut()
        {
            p.near = 2.0;
            p.far = 3.0;
        }
        set_near_far(&mut app, 0.25, 4000.0);
        app.update();
        assert_eq!(planes(&app, camera), (0.25, 4000.0));
    }

    /// `SceneCamera::SetNearFar` (0x00537780) forwards both planes to the inner camera's `SetNearFar` (slot +0x18,
    /// 0x00465670) in order, near first, far second (0x00537783-0x00537797), neither clamped nor swapped, even a near past
    /// the far: the planes read back and the camera's projection are exactly those passed.
    #[test]
    fn scene_camera_set_near_far_forwards_both_planes_in_order() {
        let (mut app, camera) = clip_app();
        for (near, far) in [(0.5, 300.0), (300.0, 0.5), (0.0, 0.0)] {
            set_near_far(&mut app, near, far);
            app.update();
            assert_eq!(*app.world().resource::<SceneClip>(), SceneClip { near, far });
            assert_eq!(planes(&app, camera), (near, far));
        }
    }

    /// `ICameraInternal::GetNear` (0x00465750, FLD [ECX+0x130]) through `SceneClip`.
    fn get_near(app: &App) -> f32 {
        app.world().resource::<SceneClip>().near
    }

    /// 0x00465750: the near plane read back is the one `SetNearFar` (0x00465670) stored, unclamped and unreplaced, even 0
    /// or one past the far plane.
    #[test]
    fn get_near_reads_back_the_near_plane_as_set() {
        let (mut app, _) = clip_app();
        for near in [0.25, 0.0, 5000.0] {
            set_near_far(&mut app, near, 4000.0);
            app.update();
            assert_eq!(get_near(&app), near);
        }
    }

    /// 0x00465750: before any other set, the near plane is the area's (0x0040AE60 through `SetNearFar`).
    #[test]
    fn get_near_starts_at_the_area_near_plane() {
        let (mut app, camera) = clip_app();
        assert_eq!(get_near(&app), AREA_NEAR);
        app.update();
        assert_eq!(get_near(&app), AREA_NEAR);
        assert_eq!(planes(&app, camera).0, AREA_NEAR);
    }

    /// 0x00465750 is a load and a return: reading the near plane does not mark the projection dirty (+0x30), so a projection
    /// changed since is not rebuilt, and the far plane stays as set.
    #[test]
    fn get_near_changes_nothing() {
        let (mut app, camera) = clip_app();
        set_near_far(&mut app, 0.5, 300.0);
        app.update();
        if let Some(mut projection) = app.world_mut().get_mut::<Projection>(camera)
            && let Projection::Perspective(p) = projection.as_mut()
        {
            p.near = 2.0;
            p.far = 3.0;
        }
        assert_eq!(get_near(&app), 0.5);
        app.update();
        assert_eq!(planes(&app, camera), (2.0, 3.0));
        assert_eq!(
            *app.world().resource::<SceneClip>(),
            SceneClip { near: 0.5, far: 300.0 }
        );
    }

    /// `ICameraInternal::GetProjectionMatrix` (0x00465AA0) through the scene camera: the matrix its projection gives now.
    fn get_projection_matrix(app: &App, camera: Entity) -> Mat4 {
        let projection = app
            .world()
            .get::<Projection>(camera)
            .expect("the scene camera has a projection");
        bevy::camera::CameraProjection::get_clip_from_view(&**projection)
    }

    /// Fixture: the depth `m` gives the point `d` metres ahead down -z.
    fn depth_at(m: Mat4, d: f32) -> f32 {
        let clip = m * Vec4::new(0.0, 0.0, -d, 1.0);
        clip.z / clip.w
    }

    /// 0x00465AAC to 0x00465ABC: a projection marked dirty by `SetNearFar` (0x00465670) is rebuilt through the camera's
    /// slot +0xA0 before it is read, so the matrix read after new planes is that of the new planes: the near plane set is
    /// the one at the near depth (Bevy's reversed depth: 1), and the one before it no longer is.
    #[test]
    fn get_projection_matrix_rebuilds_a_dirty_projection_from_the_planes_set() {
        let (mut app, camera) = clip_app();
        set_near_far(&mut app, 0.5, 300.0);
        app.update();
        let first = get_projection_matrix(&app, camera);
        assert!((depth_at(first, 0.5) - 1.0).abs() < 1e-6);
        set_near_far(&mut app, 2.0, 300.0);
        app.update();
        let second = get_projection_matrix(&app, camera);
        assert!((depth_at(second, 2.0) - 1.0).abs() < 1e-6);
        assert!((depth_at(second, 0.5) - 1.0).abs() > 1e-3);
        assert_ne!(first, second);
    }

    /// 0x00465ABC and the JZ at 0x00465AB0: the dirty flag is cleared by the rebuild, so later reads with no set between
    /// do not rebuild: a projection changed since stays as it is, not rebuilt from the planes stored, and every read gives the same
    /// matrix.
    #[test]
    fn get_projection_matrix_does_not_rebuild_a_clean_projection() {
        let (mut app, camera) = clip_app();
        set_near_far(&mut app, 0.5, 300.0);
        app.update();
        if let Some(mut projection) = app.world_mut().get_mut::<Projection>(camera)
            && let Projection::Perspective(p) = projection.as_mut()
        {
            p.near = 3.0;
        }
        app.update();
        let read = get_projection_matrix(&app, camera);
        assert!((depth_at(read, 3.0) - 1.0).abs() < 1e-6);
        app.update();
        assert_eq!(get_projection_matrix(&app, camera), read);
        assert_eq!(planes(&app, camera).0, 3.0);
    }

    /// 0x00465AC3 to 0x00465ADE (four MOVAPS of 16 bytes, +0x40 to +0x7F): the matrix the camera holds is given back whole,
    /// each of its 16 elements in its own place, none scaled and none transposed.
    #[test]
    fn get_projection_matrix_gives_back_every_element_of_the_held_matrix() {
        let mut camera = Camera::default();
        let held = projection(BUILT_FOV, BUILT_ASPECT, 1.25, BUILT_NEAR, BUILT_FAR);
        camera.computed.clip_from_view = held;
        let read = camera.clip_from_view();
        for row in 0..4 {
            for column in 0..4 {
                assert_eq!(built(read, row, column), built(held, row, column), "{row}, {column}");
            }
        }
        // The copy keeps each element at its own offset (+0x40 to +0x7F to out[0] to out[15]): m32 is -1 and m23 is not.
        assert_eq!(built(read, 3, 2), -1.0);
        assert_ne!(built(read, 2, 3), -1.0);
        assert_eq!(camera.clip_from_view(), read);
    }

    /// `CastCursorRay` 0x0070B590: the ray's origin is the pixel's near point (the slot +0x44's first output, pushed as the
    /// origin at 0x0070B66E) and its direction the far point less the near one made unit (SUBPS at 0x0070B64C,
    /// `Vector3::Normalized` 0x00451A30): the far point's distance is not kept.
    #[test]
    fn cast_cursor_ray_0x0070b590_starts_at_the_near_point_along_the_unit_direction_to_the_far() {
        let ray = Segment {
            from: Vec3::new(1.0, 2.0, 3.0),
            to: Vec3::new(1.0, 2.0 + 30.0, 3.0 + 40.0),
        }
        .ray()
        .expect("a ray");
        assert_eq!(ray.origin, Vec3::new(1.0, 2.0, 3.0));
        let d = *ray.direction;
        assert!((d - Vec3::new(0.0, 0.6, 0.8)).length() < 1e-6, "{d:?}");
        let near = Segment {
            from: Vec3::new(1.0, 2.0, 3.0),
            to: Vec3::new(1.0, 2.0 + 3.0, 3.0 + 4.0),
        }
        .ray()
        .expect("a ray");
        assert!(
            (*near.direction - d).length() < 1e-6,
            "the same direction, whatever the far point's reach"
        );
    }
}
