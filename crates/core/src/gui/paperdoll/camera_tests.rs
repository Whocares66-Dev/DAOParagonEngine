use super::super::Paperdoll;
use super::super::tests::{doll, mark, near};
use super::*;

/// A head of a fixture, over the mark.
const HEAD: Vec3 = Vec3::new(1.0, 2.0, 2.4);

/// A stage in the head preset with its camera put at the head's target by the first `UpdateCamera`.
fn head_stage() -> Paperdoll {
    let mut stage = doll();
    stage.preset = HEAD_PRESET;
    assert!(stage.update_camera(Some(HEAD)));
    stage
}

fn quat_near(a: Quat, b: Quat, slack: f32) -> bool {
    (a.x - b.x).abs() < slack && (a.y - b.y).abs() < slack && (a.z - b.z).abs() < slack && (a.w - b.w).abs() < slack
}

/// 0x007B24C3..0x007B24F9: `Multiply(stored, FromYawPitchRoll(-x, 0, 0))`, the turn after the one stored (a pitched
/// one tells the order), stored through `SetOrientation` as it comes.
#[test]
fn rotate_paperdoll_camera_0x007b2430_turns_the_figure_after_its_stored_turn() {
    let mut stage = doll();
    let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
    stage.set_orientation(stored);
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 15 0", 0.0));
    let turn = Quat::from_yaw_pitch_roll(-15.0, 0.0, 0.0);
    assert_eq!(stage.orientation, stored * turn);
    assert_ne!(stage.orientation, turn * stored);
}

/// 0x007B2442..0x007B24A7: a blend under way ends and the rig is given the target at once; the current place
/// (+0x170) is not moved, so a later drag in the head preset turns from it, not from the target.
#[test]
fn rotate_paperdoll_camera_0x007b2430_cuts_a_blend_short_at_its_target_keeping_the_current() {
    let mut stage = doll();
    assert!(stage.update_camera(None));
    let body = target_of(stage.position, 0, None).unwrap();
    stage.preset = HEAD_PRESET;
    assert!(stage.update_camera(Some(HEAD)));
    assert!(stage.camera.blending());
    let head = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
    stage.preset = 0;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 5", 0.0));
    assert!(!stage.camera.blending(), "the blend ends");
    assert!(near(stage.camera.view().0, head.place, 1e-5), "the rig at the target");
    assert!(quat_near(stage.camera.rig.orientation, head.orientation, 1e-6));
    // No blend runs on after it.
    stage.camera.update(1.0);
    assert!(near(stage.camera.view().0, head.place, 1e-5));
    // The current place is still the body's: a drag of no pitch in the head preset hands it to the rig.
    stage.preset = HEAD_PRESET;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 0", 0.0));
    assert!(near(stage.camera.view().0, body.place, 1e-5));
}

/// 0x007B2509: the attribute +0x144 is 1 or the pitch is left alone: in the body's preset the second number changes
/// neither the pitch nor the camera.
#[test]
fn rotate_paperdoll_camera_0x007b2430_pitches_only_in_the_head_preset() {
    let mut stage = doll();
    assert!(stage.update_camera(None));
    let before = stage.camera.view();
    let orientation = stage.camera.rig.orientation;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
    assert_eq!(stage.camera.pitch, PITCH);
    assert_eq!(stage.camera.view(), before);
    assert_eq!(stage.camera.rig.orientation, orientation);
}

/// 0x007B2512..0x007B255F: the change is cut so the pitch stays within -60 (0x00AFEE58) and 10 (0x00AE7D48), and
/// added (0x007B257E).
#[test]
fn rotate_paperdoll_camera_0x007b2430_holds_the_pitch_between_its_limits() {
    let mut stage = head_stage();
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -5", 0.0));
    assert_eq!(stage.camera.pitch, PITCH - 5.0, "within the limits, added as it comes");
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -100", 0.0));
    assert_eq!(stage.camera.pitch, PITCH_MIN);
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 100", 0.0));
    assert_eq!(stage.camera.pitch, PITCH_MAX);
    let held = stage.camera.view();
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 5", 0.0));
    assert_eq!(stage.camera.pitch, PITCH_MAX);
    assert!(
        near(stage.camera.view().0, held.0, 1e-5),
        "at the limit, no further turn"
    );
}

/// 0x007B2584..0x007B25FE: the degrees made radians by the double at 0x00AF14C0, `FromAxisAngle` about the current
/// orientation's x axis normalized, and the orientation is turn * current.
#[test]
fn rotate_paperdoll_camera_0x007b2430_turns_the_camera_about_its_own_x_axis() {
    let mut stage = head_stage();
    let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap().orientation;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
    let turn = Quat::from_axis_angle(start.x_axis().normalized(), degrees_to_radians(-20.0));
    assert!(quat_near(stage.camera.rig.orientation, turn * start, 1e-6));
    assert!(
        !quat_near(stage.camera.rig.orientation, start * turn, 1e-4),
        "the turn on the left"
    );
    assert!(
        stage.camera.view().1.z < start.y_axis().z,
        "a negative pitch looks further down"
    );
}

/// 0x007B25B3..0x007B25FB: the current place turns about the pivot (the head), its distance from it kept.
#[test]
fn rotate_paperdoll_camera_0x007b2430_orbits_the_camera_about_the_pivot() {
    let mut stage = head_stage();
    let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
    let turn = Quat::from_axis_angle(start.orientation.x_axis().normalized(), degrees_to_radians(-20.0));
    let place = stage.camera.view().0;
    assert!(near(place, HEAD + turn.rotate(start.place - HEAD), 1e-5));
    assert!((place.distance(HEAD) - start.place.distance(HEAD)).abs() < 1e-5);
}

/// 0x007B261C..0x007B265A: in mode 1 the rig is given the new place and orientation with 0 seconds: no blend
/// begins, and a frame after it the camera is where the drag put it.
#[test]
fn rotate_paperdoll_camera_0x007b2430_gives_the_rig_the_turn_at_once() {
    let mut stage = head_stage();
    let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
    let put = (stage.camera.view().0, stage.camera.rig.orientation);
    assert!(!near(put.0, start.place, 1e-3), "the rig moved");
    assert!(!stage.camera.blending());
    stage.camera.update(1.0);
    assert_eq!((stage.camera.view().0, stage.camera.rig.orientation), put);
}

/// 0x007B265F and 0x007B271E: `MOV AL, 1` on both ways out: handled in either preset.
#[test]
fn rotate_paperdoll_camera_0x007b2430_is_handled() {
    let mut stage = head_stage();
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 3 -2", 0.0));
    stage.preset = 0;
    assert!(stage.message("Paperdoll.RotatePaperdollCamera 3 -2", 0.0));
}

/// `HandleMessage_SetCameraPresetMessage` 0x007B49B0 calls `UpdateCamera` with the message's preset (+4): the
/// preset is the stage's, and the camera is retargeted for it.
#[test]
fn a_set_camera_preset_message_retargets_the_camera_to_its_preset() {
    let mut stage = doll();
    stage.recamera = false;
    stage.message("Paperdoll.SetCameraPreset 1", 0.0);
    assert_eq!(stage.preset, 1);
    assert!(stage.recamera, "UpdateCamera is due");
    stage.recamera = false;
    stage.message("Paperdoll.SetCameraPreset 0", 0.0);
    assert_eq!(stage.preset, 0);
    assert!(stage.recamera, "a preset back to the body is retargeted as well");
}

/// 0x007B49BD: `MOV AL, 1`, the message is handled, whichever preset it names.
#[test]
fn a_set_camera_preset_message_is_handled() {
    let mut stage = doll();
    assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
    assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
}

#[test]
fn the_body_preset_fits_the_figure_and_stands_it_left_of_the_middle() {
    // UpdateCamera 0x007B38A0: 1.1 x half the height over tan(half the field of view), 0.7 to the right.
    let t = target_of(mark(), 0, None).unwrap();
    let forward = t.orientation.rotate(Vec3::Y);
    assert!(near(
        forward,
        Vec3::new(0.0, -PITCH.to_radians().cos(), PITCH.to_radians().sin()),
        1e-5
    ));
    let right = t.orientation.rotate(Vec3::X);
    assert!(near(right, -Vec3::X, 1e-5));
    let middle = mark() + Vec3::Z * 0.95;
    let back = (middle + right * -BODY_SHIFT - t.place).dot(forward);
    assert!((back - 2.52).abs() < 0.01, "{back}");
    assert_eq!(t.pivot, middle);
}

#[test]
fn the_head_preset_is_at_the_head_by_the_read_offsets() {
    let head = Vec3::new(1.0, 2.0, 2.4);
    let t = target_of(mark(), 1, Some(head)).unwrap();
    let forward = t.orientation.rotate(Vec3::Y);
    let right = t.orientation.rotate(Vec3::X);
    let expect = head + Vec3::Z * HEAD_HEIGHT_OFFSET - forward * HEAD_DISTANCE - right * HEAD_SIDE_OFFSET;
    assert!(near(t.place, expect, 1e-5));
    assert_eq!(t.pivot, head);
}

/// 0x007B38F7: every `UpdateCamera` stores `s_pitchDegrees` at +0x164 first, whichever preset it is for. 0x007B397F
/// and 0x007B3E97: both presets' orientation (+0x1B0) is `FromYawPitchRoll(s_yawDegrees, pitch, 0)`.
#[test]
fn update_camera_0x007b38a0_sets_the_pitch_back_first_and_orients_both_presets() {
    let mut stage = doll();
    stage.camera.pitch = 5.0;
    assert!(stage.update_camera(None));
    assert_eq!(stage.camera.pitch, PITCH);

    let expect = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
    assert_eq!(target_of(mark(), 0, None).unwrap().orientation, expect);
    assert_eq!(
        target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4)))
            .unwrap()
            .orientation,
        expect
    );
}

/// 0x007B3AD0..0x007B3F99, character creation: the subject 1.9 m; the camera at the place's x and y and half the
/// height over its z (with `s_cameraHeightOffset`), `RotateVector(0, fit, 0)` taken off, then `GetXAxis` times
/// `s_bodyShiftScale`; the pivot the place raised by half the height.
#[test]
fn update_camera_0x007b38a0_places_the_body_preset_by_the_fit_and_the_shift() {
    let position = mark();
    let t = target_of(position, 0, None).unwrap();
    let half = SUBJECT_HEIGHT * 0.5;
    let o = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
    let expect = Vec3::new(position.x, position.y, CAMERA_HEIGHT_OFFSET + half + position.z)
        - o.rotate(Vec3::new(0.0, fit_distance(half, FOV), 0.0))
        - o.x_axis() * BODY_SHIFT;
    assert!(near(t.place, expect, 1e-5), "{:?} {expect:?}", t.place);
    assert_eq!(t.pivot, Vec3::new(position.x, position.y, half + position.z));
}

/// 0x007B3A9D: only the head's preset ends in `SetModelParts3And4Flag(false)`.
#[test]
fn update_camera_0x007b38a0_hides_the_weapons_in_the_head_preset_only() {
    let mut stage = doll();
    assert!(!stage.hides_weapons());
    stage.preset = HEAD_PRESET;
    assert!(stage.hides_weapons());
}

/// 0x007B3FCC: in mode 1 the field of view is set at once, 45 degrees in character creation, on the first call and
/// on a later one alike (the later one blends the place, not the view).
#[test]
fn update_camera_0x007b38a0_sets_the_field_of_view_at_once_on_every_call() {
    let mut cam = PaperdollCamera::default();
    cam.rig.fov = 10.0;
    cam.set_camera_target(target_of(mark(), 0, None).unwrap());
    assert_eq!(cam.rig.fov, FOV);
    cam.rig.fov = 10.0;
    cam.set_camera_target(target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap());
    assert_eq!(cam.rig.fov, FOV, "set at once, not blended");
}

/// 0x007B3FD9..0x007B404D: the first call makes the target the current place and orientation and gives the rig both
/// with 0 seconds; no blend is under way.
#[test]
fn update_camera_0x007b38a0_first_call_puts_the_camera_at_its_target() {
    let mut cam = PaperdollCamera::default();
    let body = target_of(mark(), 0, None).unwrap();
    cam.set_camera_target(body);
    assert_eq!(cam.view().0, body.place);
    assert!(cam.rig.orientation.dot(body.orientation).abs() > 1.0 - 1e-6);
    assert!(!cam.blending());
}

/// 0x007B4057: a later call begins the blend at 0 seconds (+0x1C0 = 1, +0x1C8 = 0) and leaves the camera where it
/// is.
#[test]
fn update_camera_0x007b38a0_later_call_begins_the_blend_from_where_the_camera_is() {
    let mut cam = PaperdollCamera::default();
    let body = target_of(mark(), 0, None).unwrap();
    cam.set_camera_target(body);
    let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
    cam.set_camera_target(head);
    assert!(cam.blending());
    assert_eq!(cam.view().0, body.place);
    assert!(cam.rig.orientation.dot(body.orientation).abs() > 1.0 - 1e-6);
    // 0 seconds elapsed: the first step's fraction is dt over the blend's seconds.
    cam.update(1.0);
    assert!(near(
        cam.view().0,
        body.place.lerp(head.place, 1.0 / BLEND_SECONDS),
        1e-5
    ));
}

/// 0x007B38A0, the head's branch: the camera's x and y start from the paperdoll's own place (+0x130 copied to
/// +0x180); only its height is the head's. A head off the figure's mark moves the pivot, not the camera across the
/// floor. The branch leaves at once with no creature, after the pitch is set back; the body's needs none in
/// character creation.
#[test]
fn the_head_presets_camera_keeps_the_paperdolls_own_x_and_y_and_needs_a_creature() {
    let over = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
    let aside = target_of(mark(), 1, Some(Vec3::new(1.3, 1.8, 2.4))).unwrap();
    assert_eq!(aside.place, over.place);
    assert_eq!(aside.pivot, Vec3::new(1.3, 1.8, 2.4));

    let mut stage = doll();
    assert!(stage.update_camera(None), "the body's preset needs no creature");
    let before = stage.camera.view();
    stage.preset = 1;
    stage.camera.pitch = 5.0;
    assert!(!stage.update_camera(None));
    assert_eq!(stage.camera.view(), before);
    assert!(!stage.camera.blending());
    assert_eq!(stage.camera.pitch, PITCH);
}

#[test]
fn a_drag_ends_a_blend_and_pitches_the_head_view_within_its_limits() {
    let mut cam = PaperdollCamera::default();
    cam.set_camera_target(target_of(mark(), 0, None).unwrap());
    let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
    cam.set_camera_target(head);
    cam.update(1.0);
    // In the body preset a drag only ends the blend.
    let mut body = cam.clone();
    body.rotate(0, 5.0);
    assert!(body.blending.is_none());
    assert_eq!(body.view().0, head.place);
    cam.update(5.0);
    // In the head preset the pitch is clamped to -60..10 from -10: 20 degrees up asks 10, 60 down asks -50.
    cam.rotate(1, 20.0);
    assert!((cam.pitch - 10.0).abs() < 1e-4);
    cam.rotate(1, -100.0);
    assert!((cam.pitch + 60.0).abs() < 1e-4);
    // The camera turned about the head: its distance from it is as it was, and it looks 50 degrees further down.
    let (place, forward) = cam.view();
    assert!(((place - head.pivot).length() - (head.place - head.pivot).length()).abs() < 1e-3);
    assert!((forward.z - (-60f32).to_radians().sin()).abs() < 1e-3, "{forward:?}");
    // An UpdateCamera sets the pitch back.
    cam.set_camera_target(head);
    assert_eq!(cam.pitch, PITCH);
}

/// A camera whose blend from the whole body's preset to the head's has begun: the camera, and the two targets.
fn blending_camera() -> (PaperdollCamera, Target, Target) {
    let mut cam = PaperdollCamera::default();
    let body = target_of(mark(), 0, None).unwrap();
    cam.set_camera_target(body);
    let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
    cam.set_camera_target(head);
    (cam, body, head)
}

/// 0x007B4C94 and 0x007B4CB4: with no blend under way nothing moves; with one under way and the current place
/// within 1e-6 squared of the target, the step is jumped over whole: the camera stays and the blend's flag stays
/// set.
#[test]
fn update_0x007b4bb0_leaves_the_camera_with_no_blend_or_at_its_target() {
    let mut cam = PaperdollCamera::default();
    let body = target_of(mark(), 0, None).unwrap();
    cam.set_camera_target(body);
    cam.update(1.0);
    assert_eq!(cam.view().0, body.place);
    assert!(!cam.blending());
    // The same target again: a blend begins, with nowhere to go.
    cam.set_camera_target(body);
    cam.update(1.0);
    cam.update(10.0);
    assert_eq!(cam.view().0, body.place);
    assert!(cam.blending(), "the flag +0x1C0 is not cleared by an arrived camera");
}

/// 0x007B4CC8..0x007B4DCF: the seconds gain `dt` and are kept; up to 4 the place is lerped and the orientation
/// slerped by elapsed / 4 from where they are, not from the blend's start, and the blend stays under way. At
/// exactly 4 seconds the fraction is 1 (the compare at 0x007B4CF3 takes the lerp where 4 is not below the seconds).
#[test]
fn update_0x007b4bb0_lerps_from_the_current_place_by_the_seconds_over_four() {
    let (mut cam, body, head) = blending_camera();
    cam.update(1.0);
    let first = body.place.lerp(head.place, 0.25);
    assert!(near(cam.view().0, first, 1e-5));
    assert!(cam.blending());
    // The seconds are kept: the next step is at 3 / 4, from the place the first step left.
    cam.update(2.0);
    let second = first.lerp(head.place, 0.75);
    assert!(near(cam.view().0, second, 1e-5));
    assert!(
        !near(cam.view().0, body.place.lerp(head.place, 0.75), 1e-3),
        "not from the start"
    );
    assert!(cam.blending());
    // 4 seconds exactly is still the lerp, at the fraction 1: at the target, the blend not yet ended.
    cam.update(1.0);
    assert!(near(cam.view().0, head.place, 1e-5));
    assert!(cam.blending());
}

/// 0x007B4CFC..0x007B4D3E: past 4 seconds the place and orientation are the target's (copied, not lerped), the flag
/// +0x1C0 is cleared and the seconds zeroed; a later `Update` moves nothing.
#[test]
fn update_0x007b4bb0_snaps_to_the_target_past_four_seconds_and_ends_the_blend() {
    let (mut cam, _, head) = blending_camera();
    cam.update(4.5);
    assert_eq!(cam.view().0, head.place);
    assert!(cam.rig.orientation.dot(head.orientation).abs() > 1.0 - 1e-6);
    assert!(!cam.blending());
    cam.update(1.0);
    assert_eq!(cam.view().0, head.place);
    assert!(!cam.blending());
}

/// 0x007B4DE6 and 0x007B4E03 (0x007B4D57 for the snap): each step hands the rig the place and the orientation with
/// 0 seconds, so the rig holds them at once, with no blend of its own.
#[test]
fn update_0x007b4bb0_gives_the_rig_each_steps_place_and_orientation_at_once() {
    let (mut cam, body, head) = blending_camera();
    cam.update(2.0);
    let place = body.place.lerp(head.place, 0.5);
    let p = cam.rig.place;
    assert!(near(Vec3::new(p[0], p[1], p[2]), place, 1e-5));
    let turn = body.orientation.slerp(head.orientation, 0.5);
    assert!(cam.rig.orientation.dot(turn).abs() > 1.0 - 1e-6);
}
