use crate::fixture::*;
use crate::*;
use paragon_math::math::Vec3;

fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
}

/// `Vector3::FromSpherical` (0x004D4990): the pitch is from straight above, the yaw from +x toward +y.
#[test]
fn from_spherical_pitch_is_from_above_and_yaw_from_x_toward_y() {
    use std::f32::consts::{FRAC_PI_2, PI};
    assert!(near(
        from_spherical(2.0, PI / 4.0, PI / 4.0),
        Vec3::new(1.0, 1.0, std::f32::consts::SQRT_2)
    ));
    for yaw in [0.0, 1.0, 2.5, -3.0] {
        let at = from_spherical(5.0, yaw, 0.0);
        assert!(near(at, Vec3::new(0.0, 0.0, 5.0)), "yaw {yaw}: {at:?}");
    }
    assert!(near(from_spherical(5.0, 0.0, FRAC_PI_2), Vec3::new(5.0, 0.0, 0.0)));
    assert!(near(
        from_spherical(5.0, FRAC_PI_2, FRAC_PI_2),
        Vec3::new(0.0, 5.0, 0.0)
    ));
    assert!(near(from_spherical(5.0, PI, FRAC_PI_2), Vec3::new(-5.0, 0.0, 0.0)));
    assert!(near(from_spherical(5.0, 0.0, PI), Vec3::new(0.0, 0.0, -5.0)));
}

#[test]
fn orbit_yaw_on_the_negative_x_axis_rounds_to_the_signed_half_turn() {
    use std::f32::consts::PI;
    assert_eq!(to_spherical(Vec3::new(-1.0, 0.0, 0.0)).1, PI);
    assert_eq!(to_spherical(Vec3::new(-1.0, -0.0, 0.0)).1, -PI);
}

/// `Vector3::FromSpherical` (0x004D4990): the point scales with the radius (loaded once at 0x004D49E0 for all three
/// products): none gives the origin, a negative one the point mirrored through it, and the length is the radius.
#[test]
fn from_spherical_scales_with_the_radius() {
    let (yaw, pitch) = (0.9, 0.6);
    assert_eq!(from_spherical(0.0, yaw, pitch), Vec3::ZERO);
    let one = from_spherical(1.0, yaw, pitch);
    assert!((one.length() - 1.0).abs() < 1e-5, "{one:?}");
    assert!(near(from_spherical(4.0, yaw, pitch), one * 4.0));
    assert!(near(from_spherical(-2.0, yaw, pitch), one * -2.0));
    assert!((from_spherical(4.0, yaw, pitch).length() - 4.0).abs() < 1e-5);
}

/// `CCCreature::UpdateMovement` (0x006BB9ED..0x006BBA1D): the countdown starts at 0.5 s (0x00B0F28C) only with the
/// rig's byte off and its float negative; a countdown running (0 or more) or a trail on is left as it is.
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

/// `CCCreature::UpdateMovement` (0x006BBB49..0x006BBB52): the controller answering false clears the trail, the byte
/// 0 and the float -1.0 (0x00AE2E00), from any state.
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

/// `TurnBehind` (0x007EE880): the bearing plus 270 is wrapped into 0..360 (`Angle::Wrap` 0x004EDD70 with 0 and
/// 360), so the yaw is never negative: facing +y (bearing 0) is 270 degrees, not -90; facing +x (bearing -90) is
/// 180, not -180; facing -y (bearing 180) is 450 brought back to 90.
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

/// `StartShake` with none running (a fresh rig, 0 and 0, or a shake that is over) is true and takes the new
/// frequencies, amplitudes and length.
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
    assert!((at.x - 0.089_401_2).abs() < 1e-6, "{at:?}");
    assert!((at.y - 0.214_950_71).abs() < 1e-6, "{at:?}");
    for _ in 0..20 {
        shake.update(0.1);
    }
    assert!(!shake.running());
    // A new start keeps the old offset until the next update.
    let last = shake.offset();
    assert!(shake.start([4.0, 0.0], [1.0, 2.0], 2.0));
    assert_eq!(shake.offset(), last);
    shake.update(0.0);
    assert_eq!(shake.offset(), Vec3::new(0.0, 2.0, 0.0));
    shake.update(MANAGER_STEP);
    shake.update(0.0);
    let at = shake.offset();
    assert!((at.x - 0.273_356_2).abs() < 1e-6, "{at:?}");
    assert!((at.y - 1.85).abs() < 1e-6, "{at:?}");
}

/// `CameraRigShake::Update` (0x006C2440, the JNZ at 0x006C2459): with the time not short of the length, nothing
/// changes, neither for a rig that never shook nor for a shake that is over.
#[test]
fn update_0x006c2440_does_nothing_with_no_shake_running() {
    let mut never = CameraShake::default();
    assert_eq!(never.offset(), Vec3::ZERO);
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

/// `CameraRigShake::Update` (0x006C2506..0x006C250C) adds the frame's time after the offset: three steps of 0.1
/// take a 0.25 s shake past its length, the third's offset still of the progress 0.8.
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
    let last = shake.offset();
    for _ in 0..3 {
        shake.update(0.1);
    }
    assert_eq!(shake.offset(), last);
}

/// `CCObject::ApplyCameraShake` (0x00695FE0) hands floats 0 and 1 as the frequencies and 2 and 3 as the amplitudes,
/// in that order (0x00696020..0x0069603F, `CameraRig::StartShake` 0x006C2390).
#[test]
fn apply_camera_shake_0x00695fe0_hands_the_floats_in_order() {
    let mut applied = CameraShake::default();
    let mut started = CameraShake::default();
    assert!(applied.apply_camera_shake_params(1000, &[2.0, 3.0, 0.5, 0.25]));
    assert!(started.start([2.0, 3.0], [0.5, 0.25], 1.0));
    assert_eq!(applied, started);
}

/// The shake lasts the effect's +0x2C milliseconds over 1000 (`StartCameraShake` 0x0079D4E8): 1500 ms runs 1.5 s.
#[test]
fn apply_camera_shake_0x00695fe0_lasts_the_effects_length() {
    let mut shake = CameraShake::default();
    assert!(shake.apply_camera_shake_params(1500, &[1.0, 1.0, 1.0, 1.0]));
    for _ in 0..14 {
        shake.update(0.1);
    }
    assert!(shake.running(), "still running at 1.4 s");
    for _ in 0..2 {
        shake.update(0.1);
    }
    assert!(!shake.running(), "over past 1.5 s");
}

/// Rect::ContainsPointWithMargin (0x0070A9B0) applies each margin to its own axis.
/// The near pixel is included and the far pixel excluded, even with a nonzero origin.
#[test]
fn rect_bounds_are_half_open_after_margins() {
    for (origin, margin, inside, outside) in [
        (
            [0.0; 2],
            [10.0, 0.0],
            [[10.0, 200.0], [789.0, 200.0]],
            [[9.0, 200.0], [790.0, 200.0]],
        ),
        (
            [0.0; 2],
            [0.0, 20.0],
            [[400.0, 20.0], [400.0, 379.0]],
            [[400.0, 19.0], [400.0, 380.0]],
        ),
        (
            [0.0; 2],
            [10.0, 20.0],
            [[15.0, 200.0], [785.0, 200.0]],
            [[400.0, 15.0], [400.0, 385.0]],
        ),
        (
            [100.0, 50.0],
            [10.0, 20.0],
            [[110.0, 200.0], [889.0, 200.0]],
            [[109.0, 200.0], [890.0, 200.0]],
        ),
        (
            [100.0, 50.0],
            [10.0, 20.0],
            [[400.0, 70.0], [400.0, 429.0]],
            [[400.0, 69.0], [400.0, 430.0]],
        ),
    ] {
        for (points, expected) in [(inside, true), (outside, false)] {
            for p in points {
                assert_eq!(
                    contains_point_with_margin(origin, [800.0, 400.0], p, margin),
                    expected,
                    "{origin:?} {margin:?} {p:?}"
                );
            }
        }
    }
}
/// 0x0070A9B0 with no margins, as `RebuildDragSelection` calls it (0 and 0 pushed at 0x007123A7, 0x007123A9) with
/// the drag's box in whole pixels: width + left is the far corner itself (0x0070A9C6..0x0070A9CB, ints), so the
/// near corner's pixel is inside, the last pixel short of the far corner is inside, and the far corner's on either
/// axis is not.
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

/// `CameraControllerExplore::GetViewBlend(true)` (0x0076EAB0): 0 at and above the close view's edge and for a NaN
/// zoom, 1 at the tactical end, and 1 less the way from that end over the band of 1.5 between.
#[test]
fn get_view_blend_0x0076eab0_is_one_less_the_way_from_the_end_over_the_band() {
    for z in [CLOSE_VIEW_ZOOM, 0.8, 1.0, f32::NAN] {
        assert_eq!(get_view_blend(z), 0.0, "z {z}");
    }
    assert_eq!(get_view_blend(-1.0), 1.0);
    for (z, want) in [(-2.5, 0.0), (-0.25, 0.5), (0.2, 0.2), (0.0, 1.0 / 3.0)] {
        assert!((get_view_blend(z) - want).abs() < 1e-6, "z {z}: {}", get_view_blend(z));
    }
}

/// Fixture: the client of the screen tests, pixels.
const ONSCREEN_CLIENT: [f32; 2] = [800.0, 400.0];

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
            on_screen(&rig, &stage.frame(), pixel_point(ONSCREEN_CLIENT, px, py), margin),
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
/// round toward the negative x axis.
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
    // A positive quarter turn from +Y faces -X.
    for (p, visible) in [
        (Vec3::new(-30.0, 0.0, 0.0), true),
        (Vec3::new(30.0, 0.0, 0.0), false),
        (Vec3::new(-30.0, 5.0, 3.0), true),
    ] {
        assert_eq!(on_screen(&rig, &stage.frame(), p, [0.0; 2]), visible, "{p:?}");
    }
}

/// `AddWheelZoomIn` (0x007EDB60) and `AddWheelZoomOut` (0x007EDB90): a notch either way counts only
/// while input 0x17, the zoom-in key, is up.
#[test]
fn handle_message_camera_zoom_out_message_0x0070bd90_gives_way_to_the_zoom_in_key() {
    for (name, notch, held, want) in [
        ("in, the key up", 1, false, 1),
        ("in, the key down", 1, true, 0),
        ("out, the key up", -1, false, -1),
        ("out, the key down", -1, true, 0),
    ] {
        assert_eq!(wheel_notch(notch, held), want, "{name}");
    }
}

/// 0x00465BB0 rounds the NDC offset before scaling to pixels. 0x00465700 truncates that float for 0x007C4D20.
#[test]
fn screen_margin_uses_the_float_offset_before_scaling() {
    let mut rig = CameraRig::default();
    rig.fov = 90.000_07;
    let stage = Stage {
        client: [800.0, 800.0],
        ..Stage::default()
    };
    // Square viewport, unit depth and unit half-angle tangent, so x is the normalized coordinate.
    let x = 0.504_999_94_f32;
    assert_eq!(viewport_pixel([x, -x], stage.client), [602.0_f32.next_down(); 2]);
    assert!(on_screen(&rig, &stage.frame(), Vec3::new(x, 1.0, 0.0), [198.0, 0.0],));
}

#[test]
fn smooth_reset_behind_glides_shortest_arc_and_cancels_on_input() {
    let mut controller = CameraController::default();
    let mut rig = CameraRig::default();
    // Character facing +X -> behind yaw is PI (180 deg).
    let mut stage = Stage {
        target: Some(Target {
            place: Vec3::ZERO,
            forward: Vec3::new(1.0, 0.0, 0.0),
            height: TALL,
            space: SPACE,
        }),
        ..Stage::default()
    };
    let _ = settle(&mut controller, &mut rig, &stage.frame(), false);

    // Move camera to +170 deg yaw (just 10 deg shy of behind, wrapped on the +PI side) and tilted pitch.
    let start_yaw = 170.0_f32.to_radians();
    let start_pitch = 115.0_f32.to_radians();
    rig.set_yaw(start_yaw);
    rig.set_pitch(start_pitch);
    let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);

    // Start smooth reset behind character facing -X? Actually let's test across the +-PI seam:
    // Character facing (-cos(10 deg), sin(10 deg)) -> behind is (+cos(10 deg), -sin(10 deg)) = -10 deg (350 deg).
    // From +10 deg to -10 deg is a -20 deg shortest arc (crossing 0), and from +170 deg to -170 deg is +20 deg.
    stage.target.as_mut().unwrap().forward = Vec3::new(170.0_f32.to_radians().cos(), 170.0_f32.to_radians().sin(), 0.0);
    // Target behind is -10 deg (= 350 deg); start at +10 deg -> shortest delta is -20 deg.
    let from_yaw = 10.0_f32.to_radians();
    rig.set_yaw(from_yaw);
    rig.set_pitch(start_pitch);
    let target = stage.target.unwrap();
    let want_yaw = turn_behind(target.forward);
    let n = (controller.setting() + 1.0) / 2.0;
    let want_pitch = ((1.0 - n) * TACTICAL_PITCH + n * RESET_PITCH).to_radians();

    controller.smooth_reset_behind(&mut rig, &target);

    // First frame must be partway along the smooth transition (not an instant jump).
    let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    let after_one = rig.yaw();
    assert!(
        after_one < from_yaw && after_one > from_yaw - 20.0_f32.to_radians(),
        "expected shortest-arc negative step from {from_yaw}, got {after_one}"
    );
    assert!(
        (rig.orbit_pitch() - start_pitch).abs() > 1e-4 && (rig.orbit_pitch() - want_pitch).abs() > 1e-3,
        "expected smooth pitch glide, got {}",
        rig.orbit_pitch()
    );

    // Finish the glide across remaining frames (~0.35 s total).
    for _ in 0..30 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    let final_err =
        ((rig.yaw() - want_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
    assert!(final_err < 1e-3, "yaw {0} did not reach {want_yaw}", rig.yaw());
    assert!(
        (rig.orbit_pitch() - want_pitch).abs() < 1e-3,
        "pitch {} did not reach {want_pitch}",
        rig.orbit_pitch()
    );

    // Directional R3 click (slight stick tilt during the click-release window) must NOT cancel the reset.
    rig.set_yaw(want_yaw + std::f32::consts::PI);
    controller.smooth_reset_behind(&mut rig, &target);
    stage.input.analog_yaw = 0.8;
    for _ in 0..6 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    stage.input.analog_yaw = 0.0;
    for _ in 0..30 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    let err_after_directional_click =
        ((rig.yaw() - want_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
    assert!(
        err_after_directional_click < 1e-3,
        "directional R3 click should still finish cleanly behind char, got err {err_after_directional_click}"
    );

    // Deliberate full right-stick push after the click grace window DOES cancel the reset.
    rig.set_yaw(want_yaw + std::f32::consts::PI);
    controller.smooth_reset_behind(&mut rig, &target);
    for _ in 0..10 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    let yaw_before_cancel = rig.yaw();
    stage.input.analog_yaw = 2.0;
    let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    stage.input.analog_yaw = 0.0;
    for _ in 0..30 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    let err_after_cancel =
        ((rig.yaw() - want_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
    assert!(
        err_after_cancel > 0.3,
        "expected reset to cancel on deliberate analog push (was {yaw_before_cancel}, ended {})",
        rig.yaw()
    );
}

#[test]
fn toggle_tactical_switches_cleanly_between_over_the_shoulder_and_tactical_view() {
    let mut controller = CameraController::default();
    let mut rig = CameraRig::default();
    let stage = Stage {
        target: Some(Target {
            place: Vec3::ZERO,
            forward: Vec3::Y,
            height: TALL,
            space: SPACE,
        }),
        ..Stage::default()
    };
    let _ = settle(&mut controller, &mut rig, &stage.frame(), false);
    assert!(!controller.is_tactical_view());
    assert_eq!(controller.setting(), 1.0);

    // Toggle from over-the-shoulder -> tactical overhead.
    controller.toggle_tactical(&rig, &stage.frame());
    assert_eq!(controller.setting(), -1.0);
    for _ in 0..90 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    assert!(controller.is_tactical_view());

    // Toggle from tactical -> over-the-shoulder close view.
    controller.toggle_tactical(&rig, &stage.frame());
    assert_eq!(controller.setting(), 1.0);
    for _ in 0..90 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    assert!(!controller.is_tactical_view());
}

#[test]
fn pan_to_target_eases_tactical_focus_without_rotating_camera() {
    let mut controller = CameraController::default();
    let mut rig = CameraRig::default();
    let mut stage = Stage {
        target: Some(Target {
            place: Vec3::ZERO,
            forward: Vec3::Y,
            height: TALL,
            space: SPACE,
        }),
        ..Stage::default()
    };
    let _ = settle(&mut controller, &mut rig, &stage.frame(), false);
    controller.toggle_tactical(&rig, &stage.frame());
    for _ in 0..90 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    assert!(controller.is_tactical_view());
    let yaw_before = rig.yaw();
    let pitch_before = rig.orbit_pitch();

    // Switch to a companion 8 m away facing the opposite direction; `pan_to_target` must ease focus
    // smoothly to the companion while leaving camera yaw and pitch untouched.
    let companion = Target {
        place: Vec3::new(8.0, 0.0, 0.0),
        forward: Vec3::new(0.0, -1.0, 0.0),
        height: TALL,
        space: SPACE,
    };
    stage.target = Some(companion);
    controller.pan_to_target(&companion);
    let _ = update(&mut controller, &mut rig, &stage.frame(), 0.1);
    assert!(
        controller.focus().x > 0.5 && controller.focus().x < 7.5,
        "focus should ease smoothly mid-transition, got {:?}",
        controller.focus()
    );
    for _ in 0..60 {
        let _ = update(&mut controller, &mut rig, &stage.frame(), 1.0 / 60.0);
    }
    assert!(
        (controller.focus().x - 8.0).abs() < 0.05 && controller.focus().y.abs() < 0.05,
        "focus should arrive on the new companion, got {:?}",
        controller.focus()
    );
    assert!(
        (rig.yaw() - yaw_before).abs() < 1e-4,
        "pan_to_target must not rotate camera yaw: {yaw_before} -> {}",
        rig.yaw()
    );
    assert!(
        (rig.orbit_pitch() - pitch_before).abs() < 1e-4,
        "pan_to_target must not change camera pitch: {pitch_before} -> {}",
        rig.orbit_pitch()
    );
}
