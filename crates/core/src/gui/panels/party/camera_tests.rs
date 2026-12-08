use super::*;
use crate::camera::camera_rig::{Data, POSITION_BLEND, POSITION_KEY};
use crate::gui::{
    panels::party::{PickerView, message},
    tree::Tree,
};
use crate::world::World;

/// A rig standing at `place`, turned `orientation`, with a field of view of 30, nothing blending.
fn rig_at(place: [f32; 4], orientation: Quat) -> CameraRig {
    let mut rig = CameraRig::default();
    rig.set_position(place, 0.0, 0);
    rig.set_orientation(orientation, 0.0, true);
    rig.set_fov(30.0, 0.0, 0);
    rig
}

fn run_out(rig: &mut CameraRig) {
    for _ in 0..30 {
        rig.update_blends(0.1);
    }
}

fn pan_target(rig: &CameraRig) -> [f32; 4] {
    match rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data) {
        Some(Data::Position { target, .. }) => target,
        other => panic!("no position blend: {other:?}"),
    }
}

/// The two pans, each with its sign along the camera's right: the left's `SUBPS` (0x007659C7) takes the x axis
/// away, the right's `ADDPS` (0x00765A17) adds it.
const PANS: [(StagePan, f32); 2] = [(StagePan::Left, -1.0), (StagePan::Right, 1.0)];

/// 0x007659AB-0x007659C7 (left) and 0x007659ED-0x00765A17 (right): the target is the final place (+0x70) less or
/// plus `GetXAxis` (0x004CBCE0) of the orientation (+0x90), the camera's own right and not the world's: unturned,
/// one metre down or up x, and the camera ends there; turned a quarter about z, the camera's right is +y.
#[test]
fn pan_goes_to_the_place_less_or_plus_the_cameras_x_axis() {
    for (pan, sign) in PANS {
        let mut rig = rig_at([1.0, 2.0, 3.0, 0.0], Quat::IDENTITY);
        pan.apply(&mut rig);
        assert_eq!(pan_target(&rig), [1.0 + sign, 2.0, 3.0, 0.0], "{pan:?}");
        run_out(&mut rig);
        assert_eq!(rig.place, [1.0 + sign, 2.0, 3.0, 0.0], "{pan:?}");

        let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut rig = rig_at([5.0, 5.0, 1.0, 0.0], turned);
        pan.apply(&mut rig);
        let right = turned.x_axis();
        assert!((right.y - 1.0).abs() < 1e-6 && right.x.abs() < 1e-6, "{right:?}");
        let target = [5.0 + sign * right.x, 5.0 + sign * right.y, 1.0 + sign * right.z, 0.0];
        assert_eq!(pan_target(&rig), target, "{pan:?}");
    }
}

/// `SetPosition` (0x007659CF, 0x00765A1F) with 1.0 seconds (`FLD1` 0x007659B0, 0x00765A00) and ease 3 (`PUSH 3`
/// 0x007659B9, 0x00765A09): a blend, not a jump; half way through its second the ease has covered more than half
/// the way (2 (table(0.75) - 0.5), about 0.71), and it ends on the target after the second. Only the place is set:
/// the orientation and the field of view stay through the pan.
#[test]
fn pan_blends_over_a_second_by_ease_3_and_moves_only_the_place() {
    for (pan, sign) in PANS {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        pan.apply(&mut rig);
        let Some(Data::Position {
            duration, ease, start, ..
        }) = rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data)
        else {
            panic!("no position blend")
        };
        assert_eq!((duration, ease, start), (PICKER_PAN_SECONDS, PICKER_PAN_EASE, [0.0; 4]));
        assert_eq!(rig.place, [0.0; 4], "nothing moves before the rig updates");
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let travelled = sign * rig.place[0];
        assert!(travelled > 0.65 && travelled < 0.76, "{pan:?}: {travelled}");
        assert!(rig.is_position_blending());
        for _ in 0..6 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [sign, 0.0, 0.0, 0.0]);
        assert!(!rig.is_position_blending());

        let mut rig = rig_at([0.0; 4], Quat::from_rotation_z(0.3));
        let (orientation, fov) = (rig.orientation, rig.fov);
        pan.apply(&mut rig);
        run_out(&mut rig);
        assert_eq!((rig.orientation, rig.fov), (orientation, fov));
        assert_ne!(rig.place, [0.0; 4]);
    }
}

/// The target is taken from the final place when the message comes: a second pan half way through the first goes
/// one metre on from where the camera has come to, and replaces the first blend (one position blend in the list).
#[test]
fn pan_during_a_pan_goes_on_from_where_the_camera_is() {
    for (pan, sign) in PANS {
        let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
        pan.apply(&mut rig);
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let midway = rig.place;
        assert!(sign * midway[0] > 0.0 && sign * midway[0] < 1.0, "{midway:?}");
        pan.apply(&mut rig);
        assert_eq!(pan_target(&rig), [midway[0] + sign, 0.0, 0.0, 0.0]);
        let blends = rig.behaviours().iter().filter(|b| b.kind == POSITION_BLEND).count();
        assert_eq!(blends, 1);
        run_out(&mut rig);
        assert_eq!(rig.place, [midway[0] + sign, 0.0, 0.0, 0.0]);
    }
}

/// `MOV AL, 0x1` (0x007659D5, 0x00765A25): handled, whatever the rig; the movie's message is kept for the game's
/// one rig, on which it pans the camera.
#[test]
fn pan_is_always_handled_on_the_games_rig() {
    for (pan, sign) in PANS {
        assert!(pan.apply(&mut CameraRig::default()));
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        let message_name = format!("GameModeController.PanCamera{pan:?}Message");
        assert!(message(&message_name, &mut t, &mut world, &mut Vec::new()));
        let pans = std::mem::take(&mut t.picker.as_mut().unwrap().pans);
        assert_eq!(pans, [pan]);
        let mut rig = rig_at([2.0, 0.0, 0.0, 0.0], Quat::IDENTITY);
        assert!(pans[0].apply(&mut rig));
        assert_eq!(pan_target(&rig), [2.0 + sign, 0.0, 0.0, 0.0]);
    }
}

/// The right twin (0x007659E0, `ADDPS` at 0x00765A17) adds the axis: the two pans go opposite ways, the same length
/// and time, so a right after a left that ran out brings the camera back.
#[test]
fn pan_left_0x00765990_and_its_right_twin_go_opposite_ways() {
    let mut rig = rig_at([3.0, 4.0, 5.0, 0.0], Quat::IDENTITY);
    handle_message_pan_camera_left_message(&mut rig);
    assert_eq!(pan_target(&rig), [2.0, 4.0, 5.0, 0.0]);
    run_out(&mut rig);
    assert!(handle_message_pan_camera_right_message(&mut rig));
    assert_eq!(pan_target(&rig), [3.0, 4.0, 5.0, 0.0]);
    run_out(&mut rig);
    assert_eq!(rig.place, [3.0, 4.0, 5.0, 0.0]);
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-5
}

/// The forward axis the stage's view reads (the rig's orientation's y axis) for a rig set by 0x007672C0.
fn forward(rig: &CameraRig) -> Vec3 {
    rig.orientation.y_axis()
}

/// `ClearBehaviours` (0x006C4410 at 0x007672D1) first: a pan under way and a look-at asked for before the stage
/// stood are gone, and nothing is left blending (the place, the turn and the field of view are each set at once).
#[test]
fn set_stage_camera_0x007672c0_clears_the_rigs_behaviours() {
    let mut rig = rig_at([0.0; 4], Quat::IDENTITY);
    handle_message_pan_camera_left_message(&mut rig);
    rig.start_look_at(7, [0.0; 4], None);
    assert!(!rig.behaviours().is_empty());
    set_stage_camera(&mut rig, (Vec3::new(1.0, 2.0, 0.0), Vec3::Y), None);
    assert!(rig.behaviours().is_empty(), "{:?}", rig.behaviours());
    assert!(!rig.is_position_blending());
}

/// `SetCollisionMode(0, true)` (0x006C2890 at 0x007672DD): the game's rig, which the explore view left in its close
/// collision with a pull, stands on the stage with no collision and no pull, so its update places the camera where
/// the stage put it.
#[test]
fn set_stage_camera_0x007672c0_clears_the_pull_in() {
    let mut rig = CameraRig::default();
    rig.set_collision_mode(crate::camera::CollisionMode::Close, false);
    set_stage_camera(&mut rig, (Vec3::new(1.0, 2.0, 0.0), Vec3::Y), None);
    assert_eq!(rig.collision_mode(), crate::camera::CollisionMode::Off);
    assert_eq!(rig.pull_in(), 0.0);
    let placed = rig.place;
    rig.update_blends(0.1);
    assert_eq!(rig.place, placed);
}

/// `SetFOV(s_fieldOfView, 0, 0)` at 0x007672F9: 30 degrees at once, no field of view blend.
#[test]
fn set_stage_camera_0x007672c0_sets_the_field_of_view_at_once() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(45.0, 2.0, 1);
    set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::Y), None);
    assert_eq!(rig.fov, STAGE_FIELD_OF_VIEW);
    assert!(!rig.has_behaviour(
        crate::camera::camera_rig::SCALAR_BLEND,
        crate::camera::camera_rig::FOV_KEY
    ));
}

/// 0x0076745A to 0x00767515: the eye is d F + P + side (F.y, -F.x, 0) + (0, 0, height), placed at once (no position
/// blend): a hero at (10, 20, 1) facing +y stands the camera 7.75 m in front of it, half a metre to its left (-x)
/// and 2.5 m up.
#[test]
fn set_stage_camera_0x007672c0_places_the_eye_from_the_heros_clone() {
    let mut rig = rig_at([100.0, 100.0, 100.0, 0.0], Quat::IDENTITY);
    let p = Vec3::new(10.0, 20.0, 1.0);
    set_stage_camera(&mut rig, (p, Vec3::Y), None);
    let eye = Vec3::Y * STAGE_DISTANCE_NARROW
        + p
        + Vec3::new(1.0, 0.0, 0.0) * STAGE_SIDE_OFFSET
        + Vec3::new(0.0, 0.0, STAGE_HEIGHT_OFFSET);
    assert_eq!(rig.place, [eye.x, eye.y, eye.z, 0.0]);
    assert!(close(eye, Vec3::new(9.5, 27.75, 3.5)), "{eye:?}");
    assert!(rig.find_behaviour(POSITION_BLEND, POSITION_KEY).is_none());
}

/// The hero's clone's orientation vector (+0x130, 0x007673CF) is used as it stands: its z counts in the step along
/// it (0x007674EE) but not in the side step, which is (F.y, -F.x, 0) (0x00767471 to 0x0076748D). A hero at the
/// origin tilted to (0, 0.8, 0.6) stands the camera at (-0.4, 6.2, 7.15).
#[test]
fn set_stage_camera_0x007672c0_takes_the_heros_orientation_vector_as_it_stands() {
    let mut rig = CameraRig::default();
    set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::new(0.0, 0.8, 0.6)), None);
    let [x, y, z, _] = rig.place;
    assert!(close(Vec3::new(x, y, z), Vec3::new(-0.4, 6.2, 7.15)), "{:?}", rig.place);
}

/// The aspect (0x00767441) compared with 1.6 (0x00767443): from 1.6 up the wide distance, below it and with no view
/// the narrow one.
#[test]
fn set_stage_camera_0x007672c0_takes_the_wide_distance_from_an_aspect_of_1_6() {
    let at = |aspect| {
        let mut rig = CameraRig::default();
        set_stage_camera(&mut rig, (Vec3::ZERO, Vec3::Y), aspect);
        rig.place[1]
    };
    assert_eq!(at(None), STAGE_DISTANCE_NARROW);
    assert_eq!(at(Some(4.0 / 3.0)), STAGE_DISTANCE_NARROW);
    assert_eq!(at(Some(1.6)), STAGE_DISTANCE_WIDE);
    assert_eq!(at(Some(16.0 / 9.0)), STAGE_DISTANCE_WIDE);
    assert_eq!(at(Some(1.59)), STAGE_DISTANCE_NARROW);
}

/// 0x0076751A to 0x0076759D: turned at once (rate 0, no rotation blend left) so the camera's forward axis is the
/// unit vector from the eye to 0.75 m over the hero, whatever way the hero faces.
#[test]
fn set_stage_camera_0x007672c0_looks_at_the_hero_three_quarters_up() {
    for facing in [Vec3::Y, Vec3::X, Vec3::new(-0.6, 0.8, 0.0)] {
        let mut rig = rig_at([0.0; 4], Quat::from_rotation_z(1.0));
        let p = Vec3::new(3.0, -4.0, 2.0);
        set_stage_camera(&mut rig, (p, facing), None);
        let [x, y, z, _] = rig.place;
        let look = (p + Vec3::new(0.0, 0.0, STAGE_LOOK_HEIGHT) - Vec3::new(x, y, z)).normalized();
        assert!(close(forward(&rig), look), "{facing:?}: {:?} {look:?}", forward(&rig));
        assert!(!rig.has_behaviour(crate::camera::camera_rig::ROTATION_BLEND, POSITION_KEY));
    }
}

/// The look is taken from the rig's place after `SetPosition` (+0x70 read at 0x00767523), not where the camera
/// stood: two rigs far apart before the call end turned the same way.
#[test]
fn set_stage_camera_0x007672c0_looks_from_the_new_place() {
    let hero = (Vec3::new(1.0, 1.0, 0.0), Vec3::Y);
    let mut near = rig_at([1.0, 9.0, 3.0, 0.0], Quat::IDENTITY);
    let mut far = rig_at([-500.0, 300.0, -40.0, 0.0], Quat::IDENTITY);
    set_stage_camera(&mut near, hero, None);
    set_stage_camera(&mut far, hero, None);
    assert!(close(forward(&near), forward(&far)));
    // Looking back at the hero (-y) and down.
    assert!(forward(&near).y < 0.0 && forward(&near).z < 0.0, "{:?}", forward(&near));
}

/// Set again over a rig a pan has moved, the stage gives the same place, turn and field of view: the placement is
/// the hero's alone.
#[test]
fn set_stage_camera_0x007672c0_again_after_a_pan_gives_the_same_camera() {
    let hero = (Vec3::new(2.0, 3.0, 0.5), Vec3::new(0.0, -1.0, 0.0));
    let mut rig = CameraRig::default();
    set_stage_camera(&mut rig, hero, Some(1.6));
    let first = rig.clone();
    handle_message_pan_camera_right_message(&mut rig);
    for _ in 0..30 {
        rig.update_blends(0.1);
    }
    assert_ne!(rig.place, first.place);
    set_stage_camera(&mut rig, hero, Some(1.6));
    assert_eq!(rig.place, first.place);
    assert_eq!(rig.fov, first.fov);
    assert!(close(forward(&rig), forward(&first)));
}
