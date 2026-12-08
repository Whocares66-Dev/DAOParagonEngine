use super::*;
use bevy::prelude::*;
use paragon_core::camera::AREA_NEAR;

/// Fixture: the game's projection matrix (`BuildProjection` 0x00A25AD0, `PerspectiveFovRH` 0x004D3A60, column
/// vectors: `clip = M * (x, y, z, 1)`) for a vertical angle `fov` (radians), the viewport's `aspect`, the
/// pixel-aspect `factor` (which multiplies the aspect alone, 0x00A25AF7) and the planes: right-handed, looking down
/// -Z, depth 0 at the near plane and 1 at the far one, the rest of the matrix zeros.
fn game_projection(fov: f32, aspect: f32, factor: f32, near: f32, far: f32) -> Mat4 {
    let cot = 1.0 / (fov / 2.0).tan();
    Mat4::from_cols(
        Vec4::new(cot / (aspect * factor), 0.0, 0.0, 0.0),
        Vec4::new(0.0, cot, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

/// Fixture: the planes.
const BUILT_NEAR: f32 = 0.5;
const BUILT_FAR: f32 = 128.5;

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

fn blend_app(mode: paragon_core::gui::GameMode, on: bool, zoom: f32) -> App {
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.init_resource::<crate::camera::GameCamera>()
        .add_plugins(crate::modes::ModesPlugin)
        .init_resource::<SplitBlend>()
        .add_systems(Update, frame_update_split_blend);
    set(&mut app, mode, on, zoom);
    app
}

fn set(app: &mut App, mode: paragon_core::gui::GameMode, on: bool, zoom: f32) {
    crate::modes::enter_for_test(app.world_mut(), mode);
    let mut game = app.world_mut().resource_mut::<crate::camera::GameCamera>();
    game.set_on(on);
    game.rig.clear_behaviours();
    game.rig.set_zoom((zoom + 1.0) / 2.0);
}

fn blend(app: &mut App) -> f32 {
    app.update();
    app.world().resource::<SplitBlend>().0
}

/// `FrameUpdate` (0x005D774C): while the explore camera orbits, the scene camera's float is 1 less the rig's eased
/// zoom (+0x24, 0 tactical to 1 close), in explore and in combat: 1 in the tactical view, 0 in the close one.
/// `ICameraInternal::SetFloat138` (0x00465690): the camera's float +0x138 takes the value given exactly, between
/// the ends as well, with no rounding or clamp; each set replaces the last, whether larger or smaller, and nothing
/// of an earlier value is kept.
#[test]
fn the_orbiting_camera_is_given_one_less_its_zoom() {
    use paragon_core::gui::GameMode;
    for mode in [GameMode::Explore, GameMode::Combat] {
        // The controller's zoom runs -1 to 1; the rig's is (zoom + 1) / 2.
        let mut app = blend_app(mode, true, -1.0);
        assert_eq!(blend(&mut app), 1.0);
        // (zoom, the float): the ends, then values between them, each set after the last.
        let sets = [
            (1.0, 0.0),
            (-0.5, 0.75),
            (-0.75, 0.875),
            (0.25, 0.375),
            (0.5, 0.25),
            (-0.5, 0.75),
            (0.5, 0.25),
        ];
        for (zoom, float) in sets {
            set(&mut app, mode, true, zoom);
            assert_eq!(blend(&mut app), float, "{mode:?} at {zoom}");
        }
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
        // The next orbit's value replaces the 0.
        set(&mut app, GameMode::Explore, true, -0.5);
        assert_eq!(blend(&mut app), 0.75, "{mode:?}");
    }
}

/// `FrameUpdate` (0x005D774A): with no orbit on the rig, outside a cutscene and a conversation, the camera's slot
/// 0x24 is not called and the float stays what the last call left. A mode the explore controller does not run in
/// has no orbit (`SwitchMode` 0x00641E7E clears the rig's behaviours), nor has the free camera.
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

/// Fixture: the planes the pick's tests cast between.
const PICK_PLANES: SceneClip = SceneClip {
    near: BUILT_NEAR,
    far: BUILT_FAR,
};

/// Fixture: [`screen_camera`] with a target of [`SCREEN`] pixels at a scale of 1, so a pixel has a place in its
/// viewport.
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

/// `UnprojectScreenPoint` (0x00A2632C to 0x00A26355): the pixel's x is 2 * (x / width - 0.5), so the viewport's
/// left edge is -1, its centre 0 and its right edge 1, times the point's half width.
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

/// `UnprojectScreenPoint` (FCHS at 0x00A263F0 and 0x00A26463): in the camera's space the near point's z is minus
/// the near distance and the far point's minus the far one, whatever the pixel.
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

/// `UnprojectScreenPoint` (0x00A263C5 to 0x00A263E7, 0x00A26438 to 0x00A2645A): a point's x is the pixel's x times
/// the distance times the tangent, times the aspect (+0x144) and the aspect-correction factor
/// (`GetAspectCorrection` 0x00A25AA0): the factor widens x and touches neither y nor z. `GetAspectCorrection` (JZ
/// at 0x00A25AA8, FLD1 at 0x00A25AC3): a camera with the flag clear has a factor of exactly 1, so its projection is
/// that of its aspect alone, whatever the driver holds (the factor 1.0 here).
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

/// `SceneCamera::ScreenPointToRay` (0x00537870) hands the pixel to `UnprojectScreenPoint` as given: the picture's
/// centre lies on the camera's axis, at minus the near and minus the far plane.
#[test]
fn screen_point_to_ray_casts_the_centre_pixel_down_the_axis() {
    let centre = unprojected(SCREEN * 0.5, 1.0, PICK_PLANES);
    assert!(close(centre.from, Vec3::new(0.0, 0.0, -BUILT_NEAR)));
    assert!(close(centre.to, Vec3::new(0.0, 0.0, -BUILT_FAR)));
}

/// `SceneCamera::ScreenPointToRay` (0x00537870) casts between the planes the camera holds now: a new far moves only
/// the far point, a new near only the near one.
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

/// `UnprojectScreenPoint` (0x00A26359 to 0x00A26395, the float at 0x00AE7BD8): a near distance of exactly 0 is 0.1
/// and so is a far one of exactly 0, each on its own; any other distance is the one stored.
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

/// `UnprojectScreenPoint` (0x00A26468 to 0x00A264B3, 0x00A264B6 to 0x00A2650E): each point leaves as a position
/// (w 1) through the camera's world matrix (+0xC0, `MultiplyVector4` 0x004D3730), its rotation and its translation
/// both.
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

/// `UnprojectScreenPoint`: the far point is the near one scaled from the eye by far over near (the same pixel pair
/// and tangent times each distance, 0x00A263B7 and 0x00A26419), so the segment lies on the pixel's ray from the
/// eye; the centre pixel's is the camera's forward axis.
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
    let m = game_projection(SCREEN_FOV, SCREEN.x / SCREEN.y, factor, BUILT_NEAR, BUILT_FAR);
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

/// Fixture: Bevy's camera as the game's is set up (reversed, infinite, the area's near plane), at the origin
/// looking down -z, y up.
fn screen_camera() -> (Camera, GlobalTransform) {
    let mut camera = Camera::default();
    let projection = PerspectiveProjection {
        fov: SCREEN_FOV,
        aspect_ratio: SCREEN.x / SCREEN.y,
        near: AREA_NEAR,
        ..default()
    };
    camera.computed.clip_from_view = bevy::camera::CameraProjection::get_clip_from_view(&projection);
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

/// `IsObjectOnScreen` (0x007C4D20): with no offset the point tested is the place itself (JZ at 0x007C4D57), so a
/// place just below the client is off it; with an offset it is the place plus the offset (ADDPS at 0x007C4D61), so
/// the same place with a metre up added is on.
#[test]
fn is_object_on_screen_tests_the_place_itself() {
    let place = at_pixel(Vec2::new(400.0, 600.25), 10.0);
    assert!(!seen(place, NO_MARGIN));
    assert!(seen(place + Vec3::Y, NO_MARGIN));
}

/// 0x007C4D20: a point behind the camera is never on the screen, though its mirrored pixel is inside the client
/// (the in-front flag is the clip z before the divide, `ProjectToScreen` 0x00465C5A; clear, it returns false at
/// 0x007C4DD2).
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

/// 0x007C4D20: no far bound (the flag at 0x00465C5A has none): a point past the far plane whose pixel is inside is
/// on the screen.
#[test]
fn is_object_on_screen_has_no_far_bound() {
    assert!(seen(at_pixel(Vec2::new(400.0, 300.0), AREA_FAR * 10.0), NO_MARGIN));
}

/// 0x007C4D20: the pixel is truncated toward zero (`ProjectToScreenInt` 0x00465700, `_ftol2_sse` 0x008E34F0): a
/// quarter pixel left of or above the client is pixel 0 and on it; a pixel and a quarter off is not.
#[test]
fn is_object_on_screen_truncates_the_pixel_toward_zero() {
    assert!(seen(at_pixel(Vec2::new(-0.25, 300.0), 10.0), NO_MARGIN));
    assert!(seen(at_pixel(Vec2::new(400.0, -0.25), 10.0), NO_MARGIN));
    assert!(!seen(at_pixel(Vec2::new(-1.25, 300.0), 10.0), NO_MARGIN));
    assert!(!seen(at_pixel(Vec2::new(400.0, -1.25), 10.0), NO_MARGIN));
}

/// 0x007C4D20 (`Rect::ContainsPointWithMargin` 0x0070A9B0 at 0x007C4E04, on the client from (0, 0)): the whole
/// pixel from the margin on, up to short of the size less it, each axis with its own margin, y down from the top.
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

/// 0x00465674 (MOV byte [ECX+0x30], 1): every call marks the projection dirty, so the camera is rebuilt with the
/// planes set, from the area's at the start, and again on a call with the same planes as the last.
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

/// 0x00465750 is a load and a return: reading the near plane (`ICameraInternal::GetNear`, FLD [ECX+0x130], through
/// `SceneClip`) does not mark the projection dirty (+0x30), so a projection changed since is not rebuilt, and the
/// far plane stays as set.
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
    assert_eq!(app.world().resource::<SceneClip>().near, 0.5);
    app.update();
    assert_eq!(planes(&app, camera), (2.0, 3.0));
    assert_eq!(
        *app.world().resource::<SceneClip>(),
        SceneClip { near: 0.5, far: 300.0 }
    );
}

/// `SceneCamera::SetNearFar` (0x00537780) forwards both planes to the inner camera's `SetNearFar` (slot +0x18,
/// 0x00465670) in order, near first, far second (0x00537783-0x00537797), neither clamped nor swapped, even a near
/// past the far: the planes read back and the camera's projection are exactly those passed.
#[test]
fn scene_camera_set_near_far_forwards_both_planes_in_order() {
    let (mut app, camera) = clip_app();
    let rows = [
        (0.5, 300.0),
        (300.0, 0.5),
        (0.0, 0.0),
        // 0x00465670 (FLD [ESP+4], FSTP [ECX+0x130]): the near plane is the first argument as given, unclamped,
        // even 0 or one past the far plane; `GetNear` (0x00465750, FLD [ECX+0x130]) reads back the one stored,
        // unreplaced.
        (0.25, 4000.0),
        (0.0, 4000.0),
        (5000.0, 4000.0),
        // 0x00465670 (FLD [ESP+8], FSTP [ECX+0x134]): the far plane is the second argument as given, unclamped,
        // even 0 or one nearer than the near plane.
        (1.0, 100.0),
        (1.0, 0.0),
        (1.0, 0.1),
        // `SceneCamera::GetFar` (0x005377C0), forwarding to `ICameraInternal::GetFar` (0x00465760), gives back the
        // stored far plane as it is, no clamp and no default: exactly the one set, a zero included, and the scene
        // camera's projection is given it (the area's before any set:
        // `set_near_far_marks_the_projection_to_be_rebuilt`).
        (AREA_NEAR, 250.0),
        (AREA_NEAR, 12345.5),
        (AREA_NEAR, 0.0),
    ];
    for (near, far) in rows {
        set_near_far(&mut app, near, far);
        app.update();
        assert_eq!(*app.world().resource::<SceneClip>(), SceneClip { near, far });
        assert_eq!(planes(&app, camera), (near, far));
    }
}

/// `ICameraInternal::GetProjectionMatrix` (0x00465AA0) through the scene camera: the matrix its projection gives
/// now.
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
/// slot +0xA0 before it is read, so the matrix read after new planes is that of the new planes: the near plane set
/// is the one at the near depth (Bevy's reversed depth: 1), and the one before it no longer is.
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

/// 0x00465ABC and the JZ at 0x00465AB0: the dirty flag is cleared by the rebuild, so later reads with no set
/// between do not rebuild: a projection changed since stays as it is, not rebuilt from the planes stored, and every
/// read gives the same matrix.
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

/// `CastCursorRay` 0x0070B590: the ray's origin is the pixel's near point (the slot +0x44's first output, pushed as
/// the origin at 0x0070B66E) and its direction the far point less the near one made unit (SUBPS at 0x0070B64C,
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
