use super::*;

/// The reshape's first property: the rig eases the zoom after the controller's whole update
/// (`GameModeExplore::UpdateCamera` 0x0070B6C0: `CameraControllerExplore::Update` 0x007714B0, then `CameraRig::Update`
/// 0x006C4C60), so the pivot's height a frame places the camera about is blended by the zoom as the frame found it, not
/// as the frame's ease left it. To a tolerance.
#[test]
fn the_rig_eases_the_zoom_after_the_controller_0x0070b6c0() {
    let mut b = Bench::tactical();
    b.frame(wheel(1), FRAME);
    b.frames(In::default(), FRAME, 6);
    let found = b.zoom();
    b.frame(In::default(), FRAME);
    assert!(b.zoom() > found && b.zoom() < 0.5);
    // `GetPivotOffset` (0x0076F640): under 0.5 the height goes to 1.8 by t = 1 - |z + 1| / 1.5.
    let t = 1.0 - (found + 1.0) / 1.5;
    let height = (1.0 - t) * TALL + t * 1.8;
    assert!(
        close(b.pivot.z - b.focus().z, height, 1e-5),
        "{} against {height}",
        b.pivot.z - b.focus().z
    );
}

// Rules of the area that the page's properties do not reach, pinned at the same boundary.

/// `PullToParty` (0x0076FDD0): with a pan kept and no party member in view, the pull's speed grows by 30 m/s a second
/// and the pan moves by it toward the member nearest the focus; back in view the speed falls by 900 a second to
/// nothing. To a tolerance.
#[test]
fn a_party_out_of_view_pulls_the_pan_back_0x0076fdd0() {
    let mut b = Bench::tactical();
    b.frames(
        In {
            arrows: [1, 0],
            ..In::default()
        },
        FRAME,
        15,
    );
    let pan = b.focus().x - b.at.x;
    // The creature gone 40 m off in one frame: out of the camera's view as it was drawn.
    b.at.x -= 40.0;
    b.frame(In::default(), SHORT);
    let pulled = 30.0 * SHORT * SHORT;
    assert!(
        close(b.focus().x - b.at.x, pan - pulled, 1e-4),
        "{} against {}",
        b.focus().x - b.at.x,
        pan - pulled
    );
    // The camera over the new focus shows it again: the speed is gone within the frame, and the pan stays.
    let pan = b.focus().x - b.at.x;
    b.frames(In::default(), SHORT, 3);
    assert!(close(b.focus().x - b.at.x, pan, 1e-4));
}

/// `KeepInView` (0x00770BB0) and `IsHostileTargetInCentre` (0x00770A10): the tactical view follows the creature, unless
/// a hostile target is in the screen's centre and the selected members are inside the margins, where it holds still. To
/// a tolerance.
#[test]
fn the_tactical_view_holds_still_about_a_hostile_target_in_its_centre_0x00770bb0() {
    let mut b = Bench::tactical();
    b.at.x += 1.0;
    b.frame(In::default(), SHORT);
    assert!(close(b.focus().x, 1.0, 1e-4), "the view follows: {:?}", b.focus());
    let mut b = Bench::tactical();
    b.hostile = vec![b.focus()];
    b.at.x += 1.0;
    b.frame(In::default(), SHORT);
    assert!(close(b.focus().x, 0.0, 1e-4), "the view holds: {:?}", b.focus());
}

/// `EaseTacticalHeight` (0x00770030): the height the tactical view looks at is the highest member's less the margin
/// (0.25 x 20 m x cos 45), and never under the members' mean. To a tolerance.
#[test]
fn the_partys_height_is_under_its_highest_member_and_not_under_its_mean_0x00770030() {
    let member = |z: f32| member_at(Vec3::new(0.0, 0.0, z), false);
    assert_eq!(party_height(&[]), None);
    let high = [member(1.0), member(9.0), member(4.0)];
    assert_eq!(party_height(&high), Some(5.464_464));
    assert_eq!(party_height(&[member(0.0), member(0.0), member(3.0)]), Some(1.0));
    assert!(close(
        party_height(&[member(0.0), member(10.0)]).unwrap(),
        6.464_464,
        1e-4
    ));
    assert!(close(party_height(&[member(0.0), member(2.0)]).unwrap(), 1.0, 1e-6));
}

/// `SnapToTarget` (0x0076FCE0): the focus at the creature at once, the pan gone. Exact.
#[test]
fn a_snap_puts_the_focus_on_the_creature_and_drops_the_pan_0x0076fce0() {
    let mut b = Bench::tactical();
    b.frames(
        In {
            arrows: [1, 0],
            ..In::default()
        },
        FRAME,
        15,
    );
    assert!(b.focus().x > 4.0);
    b.controller.snap_to_target(b.at);
    assert_eq!(b.focus().x, b.at.x);
    b.frame(In::default(), FRAME);
    assert_eq!(b.focus().x, b.at.x);
}

/// The constructors (`CameraRig` 0x006C3E80, `CameraControllerExplore` 0x0076F890): a process starts with the setting
/// at the close end and the view close, the rig's field of view 60 degrees, no behaviours, no collision and no pull.
/// Exact.
#[test]
fn a_process_starts_in_the_close_view_with_an_empty_rig_0x0076f890() {
    let (controller, rig) = (CameraController::default(), CameraRig::default());
    assert_eq!(controller.setting(), 1.0);
    assert!(!controller.is_tactical_view() && !controller.is_pan_dragging());
    assert_eq!(rig.fov, 60.0);
    assert!(rig.behaviours().is_empty());
    assert_eq!(
        (rig.collision_mode(), rig.pull_in(), rig.zoom()),
        (CollisionMode::Off, 0.0, 0.0)
    );
}

/// After a switch of mode the zoom is on the setting at once (`ClearBehaviours` 0x006C4410 zeroes the rig's zoom with
/// its records; `SetZoom` 0x006C2BF0, finding no orbit, writes it straight, from `SyncZoomToScene` 0x0076FD70 on the
/// entry to explore and from the update's base step before `ApplyOrbit` 0x0076EFA0 starts the orbit anew). To a
/// tolerance.
#[test]
fn after_a_switch_of_mode_the_zoom_is_on_the_setting_at_once_0x006c2bf0() {
    let mut b = Bench::new();
    b.frame(wheel(-3), FRAME);
    assert!(b.zoom() > b.setting() + 0.1, "the ease has only begun");
    b.rig.clear_behaviours();
    assert!(!b.rig.has_orbit() && b.rig.zoom() == 0.0);
    b.controller.sync_zoom_to_scene(&mut b.rig, false, Some(b.at));
    b.frame(In::default(), FRAME);
    assert!(b.rig.has_orbit() && b.rig.has_look_at());
    assert!(
        close(b.zoom(), b.setting(), 1e-6),
        "{} against {}",
        b.zoom(),
        b.setting()
    );
    assert!(!b.controller.is_tactical_view());
    // Tactical view re-entry rebuilds behaviours and keeps the tactical setting.
    let mut b = Bench::tactical();
    let setting = b.setting();
    b.rig.clear_behaviours();
    assert!(b.rig.behaviours().is_empty() && b.rig.zoom() == 0.0);
    b.controller.sync_zoom_to_scene(&mut b.rig, false, Some(b.at));
    b.frame(In::default(), FRAME);
    assert!(b.rig.has_orbit() && b.rig.has_look_at());
    assert_eq!(b.setting(), setting);
    assert!(close(b.zoom(), setting, 1e-6), "{} against {setting}", b.zoom());
    assert!(b.controller.is_tactical_view());
}

/// `World::IsObjectOnScreen` (0x007C4D20) for the rig's camera: a point nearer than the near plane is off the screen; a
/// pixel within one left of the client still counts (the pixel is truncated toward zero); the margins are taken from
/// both ends. Exact.
#[test]
fn a_point_is_on_the_screen_past_the_near_plane_and_inside_the_margins_0x007c4d20() {
    let mut b = Bench::new();
    // A rig as made: at the origin, looking along +y, 60 degrees.
    b.rig = CameraRig::default();
    let seen = |b: &mut Bench, p: Vec3, margin: [f32; 2]| {
        b.with_frame(In::default(), |_, rig, frame| on_screen(rig, frame, p, margin))
    };
    assert!(seen(&mut b, Vec3::new(0.0, 1.0, 0.0), [0.0; 2]));
    assert!(!seen(&mut b, Vec3::new(0.0, NEAR / 2.0, 0.0), [0.0; 2]));
    assert!(!seen(&mut b, Vec3::new(0.0, -1.0, 0.0), [0.0; 2]));
    // A pixel's place at a metre's depth: x = ndc x tan(30 degrees) x aspect.
    let half = 30f32.to_radians().tan() * (CLIENT[0] / CLIENT[1]);
    let at = |pixel: f32| Vec3::new((pixel / CLIENT[0] * 2.0 - 1.0) * half, 1.0, 0.0);
    assert!(seen(&mut b, at(-0.5), [0.0; 2]));
    assert!(!seen(&mut b, at(-1.5), [0.0; 2]));
    assert!(seen(&mut b, at(320.5), [320.0, 0.0]));
    assert!(!seen(&mut b, at(319.5), [320.0, 0.0]));
    assert!(!seen(&mut b, at(960.5), [320.0, 0.0]));
}

/// `ReadInput` (0x007EDC60), the keys: a turn key's rate is 0.1 at once and grows 3 a second to 1, left negative, and
/// is nothing while a drag is latched; `InvertXAxis` turns the yaw's rate over; a pitch key adds 0.4 to the pitch's. To
/// a tolerance (a settled rate r turns the camera by 3 x r a second through the lag).
#[test]
fn the_turn_keys_ramp_the_axes_invert_and_the_pitch_keys_tilt_0x007edc60() {
    let left = In {
        turn: -1,
        ..In::default()
    };
    // The first frame's rate is -0.1, handed to the rig negated.
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(left, FRAME);
    assert!(close(b.yaw() - yaw, 0.001_511_667, 1e-6), "{}", b.yaw() - yaw);
    // Held past a third of a second the rate is -1: three radians a second once the lag has settled.
    b.frames(left, FRAME, 90);
    let yaw = b.yaw();
    b.frame(left, FRAME);
    assert!(close(b.yaw() - yaw, 3.0 * FRAME, 1e-3), "{}", b.yaw() - yaw);
    // The other key turns the other way; latched, neither turns.
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(
        In {
            turn: 1,
            ..In::default()
        },
        FRAME,
    );
    assert!(close(b.yaw() - yaw, -0.001_511_667, 1e-6));
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(In { latched: true, ..left }, FRAME);
    assert_eq!(b.yaw(), yaw);
    // InvertXAxis: the same drag turns the other way.
    let drag = In {
        look: true,
        latched: true,
        mouse: [10, 0],
        ..In::default()
    };
    let (mut plain, mut inverted) = (Bench::new(), Bench::new());
    inverted.invert[0] = true;
    let yaw = plain.yaw();
    plain.frame(drag, FRAME);
    inverted.frame(drag, FRAME);
    assert!(close(plain.yaw() - yaw, -(inverted.yaw() - yaw), 1e-6));
    // A pitch key: 0.4 on the pitch's rate, up lowering the angle from straight above.
    let mut b = Bench::new();
    b.frames(
        In {
            tilt: 1,
            ..In::default()
        },
        FRAME,
        30,
    );
    let pitch = b.pitch();
    b.frame(
        In {
            tilt: 1,
            ..In::default()
        },
        FRAME,
    );
    assert!(
        close(pitch - b.pitch(), 3.0 * 0.4 * FRAME, 1e-3),
        "{}",
        pitch - b.pitch()
    );
}

/// `ReadInput` (0x007EDC60), the screen's edge: with `ScreenEdgePanning` on, no pan key and the pan button up, a cursor
/// within a pixel of the client's left edge pans left as the left key does; a pan key wins over it. To a tolerance.
#[test]
fn the_screens_edge_pans_the_tactical_view_as_a_key_does_0x007edc60() {
    let at_edge = In {
        cursor: Some([0, 300]),
        edge: Some([0.0, 300.0]),
        ..In::default()
    };
    // The option off: nothing.
    let mut b = Bench::tactical();
    b.frames(at_edge, FRAME, 15);
    assert_eq!(b.focus().x, 0.0);
    // On: 20 m/s to the camera's left.
    b.edge_panning = true;
    b.frames(at_edge, FRAME, 15);
    assert!(close(b.focus().x, -5.0, 2e-2), "{:?}", b.focus());
    // The pan button down keeps the edge out; a pan key is the pan.
    let x = b.focus().x;
    b.frames(In { pan: true, ..at_edge }, FRAME, 5);
    assert!(close(b.focus().x, x, 1e-4), "{:?}", b.focus());
    b.frames(
        In {
            arrows: [1, 0],
            ..at_edge
        },
        FRAME,
        15,
    );
    assert!(close(b.focus().x, x + 5.0, 2e-2), "{:?}", b.focus());
    // A missing edge or an unavailable (-1) sentinel cursor stops edge panning.
    let x = b.focus().x;
    for edge in [None, Some([-1.0, 0.0])] {
        b.frames(In { edge, ..at_edge }, FRAME, 5);
        assert!(close(b.focus().x, x, 1e-4), "edge {edge:?}: {:?}", b.focus());
    }
}

/// The blocked tactical view (`CameraRig::UpdateTacticalCollision` 0x006C3180, `OnZoomChanged` 0x0076FAA0,
/// `ReleaseBlockedTactical` 0x0076FBC0): a tactical camera whose place is in the level takes the setting back to 0.5
/// with no input and holds it there; once the wide test of the far place passes the setting goes back to -1. Exact.
#[test]
fn a_tactical_camera_in_the_level_comes_in_until_its_far_place_is_clear_0x0076fbc0() {
    let mut b = Bench::tactical();
    b.scene.blocked_far = Some(10.0);
    b.frames(In::default(), FRAME, 200);
    assert_eq!(b.setting(), 0.5);
    assert!(close(b.zoom(), 0.5, 1e-5), "{}", b.zoom());
    b.scene.blocked_far = None;
    b.frames(In::default(), FRAME, 200);
    assert_eq!(b.setting(), -1.0);
    assert!(close(b.zoom(), -1.0, 1e-6), "{}", b.zoom());
}
