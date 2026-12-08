use super::super::action_update::STAGE_CAMERA_DEFAULT_FOV;
use super::super::{
    Action, ActorState, Ctx, PlayerState, SNAP_FAR_RANGE, SNAP_NEAR_RANGE, action_jump_to_place_on_bind,
    get_ground_delta, jump_to_place_pose, snap_to_walkmesh, update_action,
};
use super::{Cameras, action, actor, jump_to_camera_at, near, same_turn, stage_camera_pose, two_cell_grid};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::tests_support::cut;
use crate::conversation::cutscene::tests_support::{FakeHost, UNTURNED};
use crate::math::{Quat, Vec3};
use std::f32::consts::FRAC_PI_2;

/// 0x007DF318, 0x007DF45D: the camera is found by the action's first update alone (the done byte +0x46, which the
/// constructor 0x007DC450 clears at 0x007DC55D); every later one puts back that pose without asking for the stage
/// camera again.
#[test]
fn action_jump_to_camera_update_0x007df2f0_finds_its_camera_once() {
    let host = Cameras {
        camera: Some(stage_camera_pose()),
        ..Cameras::default()
    };
    let mut state = ActorState::default();
    assert!(state.jumps.is_empty(), "no pose found before any update");
    jump_to_camera_at(&host, 1.0, &mut state);
    jump_to_camera_at(&host, 2.0, &mut state);
    jump_to_camera_at(&host, 3.0, &mut state);
    assert_eq!(host.asked.get(), 1);
    assert_eq!(state.position, Some(stage_camera_pose().position));
}

/// 0x007DF45D with no `PlaceStageCamera` placing anything: the pose stays the constructor's (0x007DC450:
/// +0x50..+0x58 zero, +0x60..+0x6C the unit quaternion, +0x70 the 60.0 at 0x00ADEF18), the world's origin unturned
/// (not the stage's place) with a field of view of [`STAGE_CAMERA_DEFAULT_FOV`], and it is not looked for again.
#[test]
fn action_jump_to_camera_update_0x007df2f0_without_a_camera_takes_the_constructors_pose() {
    let host = Cameras::default();
    let mut state = ActorState::default();
    jump_to_camera_at(&host, 1.0, &mut state);
    assert_eq!(state.position, Some(Vec3::ZERO));
    assert_eq!(state.orientation, Some(Quat::IDENTITY));
    assert_eq!(state.fov, Some(STAGE_CAMERA_DEFAULT_FOV));
    assert_eq!(STAGE_CAMERA_DEFAULT_FOV, 60.0);
    jump_to_camera_at(&host, 2.0, &mut state);
    assert_eq!(host.asked.get(), 1);
}

/// 0x007DF461..0x007DF483: each update sets the actor's place, its turn and its field of view (+0x64) from the
/// pose, over whatever set them since.
#[test]
fn action_jump_to_camera_update_0x007df2f0_puts_the_pose_back_on_every_update() {
    let host = Cameras {
        camera: Some(stage_camera_pose()),
        ..Cameras::default()
    };
    let mut state = ActorState::default();
    jump_to_camera_at(&host, 1.0, &mut state);
    state.position = Some(Vec3::new(9.0, 9.0, 9.0));
    state.orientation = Some(Quat::IDENTITY);
    state.fov = Some(90.0);
    jump_to_camera_at(&host, 2.0, &mut state);
    let pose = stage_camera_pose();
    assert_eq!(state.position, Some(pose.position));
    assert_eq!(state.orientation, Some(pose.orientation));
    assert_eq!(state.fov, pose.fov);
}

/// 0x007DA503..0x007DA510: the first trace is from [`SNAP_NEAR_RANGE`] above the place; when it meets ground that
/// is the answer and the far trace is never cast.
#[test]
fn snap_to_walkmesh_0x007da4f0_a_near_hit_answers_without_the_far_trace() {
    let ranges = std::cell::RefCell::new(Vec::new());
    let snapped = snap_to_walkmesh(Vec3::new(1.0, 2.0, 3.0), |_, range| {
        ranges.borrow_mut().push(range);
        Some(0.5)
    });
    assert_eq!(snapped, Some(Vec3::new(1.0, 2.0, 0.5)));
    assert_eq!(ranges.into_inner(), vec![SNAP_NEAR_RANGE]);
}

/// The near ray wins over ground the far ray would meet higher up: over
/// [`crate::conversation::cutscene::actor::trace_ground_height`] (the highest accepted hit below the ray's start),
/// an actor under a floor 50 above it snaps to the ground 1 above it.
#[test]
fn snap_to_walkmesh_0x007da4f0_prefers_ground_within_the_near_range() {
    let ground = [(1.0, false), (50.0, false)];
    let trace = |at: Vec3, range: f32| {
        let below: Vec<(f32, bool)> = ground.iter().copied().filter(|h| h.0 <= at.z + range).collect();
        crate::conversation::cutscene::actor::trace_ground_height(&below)
    };
    assert_eq!(snap_to_walkmesh(Vec3::ZERO, trace), Some(Vec3::new(0.0, 0.0, 1.0)));
    // From well above both the far ray would have found the floor, as the near one does from there.
    assert_eq!(
        snap_to_walkmesh(Vec3::new(0.0, 0.0, 49.0), trace),
        Some(Vec3::new(0.0, 0.0, 50.0))
    );
}

/// 0x007DA513..0x007DA520: when the near trace meets nothing, a second is cast at the same place from
/// [`SNAP_FAR_RANGE`], and its hit is the answer.
#[test]
fn snap_to_walkmesh_0x007da4f0_falls_back_to_the_far_trace_at_the_same_place() {
    let at = Vec3::new(1.0, 2.0, 3.0);
    let calls = std::cell::RefCell::new(Vec::new());
    let snapped = snap_to_walkmesh(at, |p, range| {
        calls.borrow_mut().push((p, range));
        (range == SNAP_FAR_RANGE).then_some(-4.0)
    });
    assert_eq!(snapped, Some(Vec3::new(1.0, 2.0, -4.0)));
    assert_eq!(calls.into_inner(), vec![(at, SNAP_NEAR_RANGE), (at, SNAP_FAR_RANGE)]);
}

/// 0x007DA525: with neither trace meeting ground the snap answers false, and the place is left as it is.
#[test]
fn snap_to_walkmesh_0x007da4f0_with_no_ground_answers_none() {
    assert_eq!(snap_to_walkmesh(Vec3::new(1.0, 2.0, 3.0), |_, _| None), None);
}

/// 0x007DC890: the snapped z less the place's world z (0x007DC913), up where the ground is above and down where
/// below.
#[test]
fn get_ground_delta_is_the_snapped_z_less_the_places_world_z() {
    let stage = (Vec3::new(10.0, 20.0, 5.0), Quat::IDENTITY);
    let local = Vec3::new(1.0, 2.0, 0.5);
    // The world place is at z 5.5.
    assert!((get_ground_delta(local, stage, |_, _| Some(7.0)) - 1.5).abs() < 1e-5);
    assert!((get_ground_delta(local, stage, |_, _| Some(3.0)) + 2.5).abs() < 1e-5);
    assert_eq!(get_ground_delta(local, stage, |_, _| Some(5.5)), 0.0);
}

/// 0x007DC8D0/0x007DC8DB: the place is turned by the stage's orientation and moved by its position before the snap,
/// and the delta is against that world z, not the stage-local one.
#[test]
fn get_ground_delta_snaps_the_place_turned_and_moved_by_the_stage() {
    // A quarter turn about x lifts the local +y place to +z: (0, 2, 0) is (10, 0, 3) in the world.
    let stage = (Vec3::new(10.0, 0.0, 1.0), Quat::from_rotation_x(FRAC_PI_2));
    let ground = |p: Vec3, _: f32| near(p, Vec3::new(10.0, 0.0, 3.0)).then_some(4.0);
    assert!((get_ground_delta(Vec3::new(0.0, 2.0, 0.0), stage, ground) - 1.0).abs() < 1e-5);
    // A quarter turn about z moves the local +x place to +y: ground under (11, 0) is not under (10, 1).
    let turned = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(FRAC_PI_2));
    let under = |p: Vec3, _: f32| near(p, Vec3::new(10.0, 1.0, 0.0)).then_some(2.0);
    assert!((get_ground_delta(Vec3::new(1.0, 0.0, 0.0), turned, under) - 2.0).abs() < 1e-5);
    let elsewhere = |p: Vec3, _: f32| near(p, Vec3::new(11.0, 0.0, 0.0)).then_some(2.0);
    assert_eq!(get_ground_delta(Vec3::new(1.0, 0.0, 0.0), turned, elsewhere), 0.0);
}

/// 0x007DC90D -> 0x007DC927: neither of `SnapToWalkmesh`'s rays meets ground, the delta is exactly 0, however far
/// the place stands off the stage.
#[test]
fn get_ground_delta_is_zero_with_no_ground() {
    let stage = (Vec3::new(0.0, 0.0, 50.0), Quat::IDENTITY);
    assert_eq!(get_ground_delta(Vec3::new(3.0, 4.0, -7.0), stage, |_, _| None), 0.0);
}

/// 0x007D3600 under 0x007DC890: a place the stage lacks is the stage-local origin (the out vector zeroed), so the
/// trace is asked at the stage's own position, however the stage is turned, and the delta is against the stage's z.
#[test]
fn get_ground_delta_of_a_place_the_stage_lacks_is_the_grounds_at_the_stage() {
    let stage = (Vec3::new(4.0, -6.0, 2.0), Quat::from_rotation_x(FRAC_PI_2));
    let ground = |p: Vec3, _: f32| near(p, Vec3::new(4.0, -6.0, 2.0)).then_some(2.75);
    assert!((get_ground_delta(Vec3::ZERO, stage, ground) - 0.75).abs() < 1e-5);
}

/// 0x007DC720: with no stage file the pose is the constructor's, the origin unmoved and the stage's turn alone.
#[test]
fn a_jump_with_no_stage_file_stays_at_the_origin() {
    let q = Quat::from_rotation_z(0.5);
    let (at, turn) = jump_to_place_pose(false, |_| None, "a", "", Vec3::new(5.0, 0.0, 0.0), q, |p| p + Vec3::Z);
    assert_eq!((at, turn), (Vec3::ZERO, q));
}

/// 0x007DC720: a place found is turned by the stage, moved to it and snapped; a look-at place replaces its turn by
/// the yaw toward it, and a place not found still goes through the stage and the snap from the origin.
#[test]
fn a_jump_places_through_the_stage_and_faces_its_look_at() {
    let places = |tag: &str| match tag {
        "a" => Some((Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_z(1.0))),
        "b" => Some((Vec3::new(1.0, 2.0, 0.0), Quat::IDENTITY)),
        _ => None,
    };
    let s = Vec3::new(10.0, 0.0, 0.0);
    let (at, turn) = jump_to_place_pose(true, places, "a", "", s, Quat::IDENTITY, |p| p + Vec3::Z);
    assert_eq!(at, Vec3::new(11.0, 0.0, 1.0));
    assert!((turn.yaw() - Quat::from_rotation_z(1.0).yaw()).abs() < 1e-3);
    // "b" is straight along +y from "a": a yaw of 0.
    let (_, facing) = jump_to_place_pose(true, places, "a", "b", s, Quat::IDENTITY, |p| p);
    assert!(facing.yaw().abs() < 1e-3);
    let (missing, unturned) = jump_to_place_pose(true, places, "none", "b", s, Quat::IDENTITY, |p| p);
    assert_eq!((missing, unturned), (s, Quat::IDENTITY));
}

/// A host with a stage file holding the place "a" at (0.5, 0.5, 0) turned a quarter about z, and ground at
/// `ground`.
struct Staged {
    ground: Option<f32>,
}

impl FakeHost for Staged {
    fn trace_ground_height(&self, _: Vec3, _: f32) -> Option<f32> {
        self.ground
    }
    fn has_stage_file(&self) -> bool {
        true
    }
    fn stage_place(&self, tag: &str) -> Option<(Vec3, Quat)> {
        (tag == "a").then(|| (Vec3::new(0.5, 0.5, 0.0), Quat::from_rotation_z(FRAC_PI_2)))
    }
}

/// A JumpToPlace to the place "a", updated at `t` on `stage` over [`Staged`] and the two-cell grid, from `state`.
fn jump_at(host: &Staged, stage: (Vec3, Quat), t: f32, state: &mut ActorState) {
    let mut x = action(ActionKind::JumpToPlace, 10, 0.0, 4.0);
    x.tag = "a".into();
    let actors = [actor(7, vec![x])];
    let grid = two_cell_grid();
    let ctx = Ctx {
        stage,
        grid: Some(&grid),
        light_occlusion: true,
        ..cut(&actors, host)
    };
    let mut player = PlayerState::default();
    update_action(&ctx, 0, 0, t, state, &mut player);
}

/// 0x007DC72D and 0x007DC856: the pose is found by the first update alone; a later one, with the stage moved and
/// the ground changed, puts the actor at the stored pose again.
#[test]
fn action_jump_to_place_update_0x007dc720_finds_the_pose_once() {
    let mut state = ActorState::default();
    jump_at(&Staged { ground: Some(2.0) }, UNTURNED, 1.0, &mut state);
    let first = (state.position, state.orientation);
    assert_eq!(first.0, Some(Vec3::new(0.5, 0.5, 2.0)));
    jump_at(
        &Staged { ground: Some(7.0) },
        (Vec3::new(9.0, 0.0, 0.0), Quat::from_rotation_z(1.0)),
        2.0,
        &mut state,
    );
    assert_eq!((state.position, state.orientation), first);
}

/// A JumpToPlace to the place "a" of [`Staged`], starting at `start`.
fn jump_from(start: f32) -> Action {
    let mut x = action(ActionKind::JumpToPlace, 10, start, 4.0);
    x.tag = "a".into();
    x
}

/// Each of `actions` of one actor told it is bound (`Actor::Bind`'s loop at 0x007E3A35, each action's slot +0x20),
/// over `host`, an unturned stage at the origin and the two-cell grid.
fn bound_with(host: &Staged, actions: Vec<Action>, state: &mut ActorState) {
    let actors = [actor(7, actions)];
    let grid = two_cell_grid();
    let ctx = Ctx {
        grid: Some(&grid),
        light_occlusion: true,
        ..cut(&actors, host)
    };
    for n in 0..actors[0].actions.len() {
        action_jump_to_place_on_bind(&ctx, 0, n, state);
    }
}

/// Whether the actor stands at "a" as the jump puts it with ground at 2: its place on the ground, its base there,
/// the place's quarter turn, and the pose recorded for action `n`.
fn jumped_to_a(state: &ActorState, n: usize) -> bool {
    let at = Vec3::new(0.5, 0.5, 2.0);
    state.position == Some(at)
        && state.base == at
        && state
            .orientation
            .is_some_and(|q| same_turn(q, Quat::from_rotation_z(FRAC_PI_2)))
        && state.jumps.contains_key(&n)
}

/// 0x007CD3C2..0x007CD3DB: a jump that starts at 0 (0 is not less than the start, C0 clear) is updated at bind, so
/// its actor stands at its place, its base there and turned as the place, before any step.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_jumps_a_start_of_zero() {
    let mut state = ActorState::default();
    bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(0.0)], &mut state);
    assert!(jumped_to_a(&state, 0), "{:?} {:?}", state.position, state.orientation);
}

/// 0x007CD3C2..0x007CD3DB: a jump that starts before 0 is updated at bind the same way.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_jumps_a_start_before_zero() {
    for start in [-1.0, -0.001] {
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(start)], &mut state);
        assert!(jumped_to_a(&state, 0), "start {start}");
    }
}

/// The JNZ at 0x007CD3CA to the RET at 0x007CD3E0: a jump that starts after 0 does nothing at bind; the actor keeps
/// the pose it was bound or drawn with, no pose is found, and the jump is the step's.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_leaves_a_later_start_to_the_step() {
    for start in [0.5, 0.001, f32::MIN_POSITIVE] {
        let mut state = ActorState::default();
        bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(start)], &mut state);
        assert_eq!(state.position, None, "start {start}");
        assert_eq!(state.orientation, None, "start {start}");
        assert!(state.jumps.is_empty(), "start {start}");
    }
}

/// FCOM at 0x007CD3C2 against a NaN start is unordered, which sets C0: the JNZ at 0x007CD3CA is taken and nothing
/// is done.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_does_nothing_for_a_nan_start() {
    let mut state = ActorState::default();
    bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(f32::NAN)], &mut state);
    assert_eq!(state.position, None);
    assert_eq!(state.orientation, None);
    assert!(state.jumps.is_empty());
}

/// The bind's `Update` (CALL 0x007CD3DB) sets the action's done byte (+0x48, 0x007DC856): a later step's update of
/// the same action puts the actor at the pose found at bind, though the ground has changed since.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_the_pose_found_at_bind_stands_for_the_step() {
    let mut state = ActorState::default();
    bound_with(&Staged { ground: Some(2.0) }, vec![jump_from(0.0)], &mut state);
    let found = (state.position, state.orientation);
    state.position = Some(Vec3::new(9.0, 9.0, 9.0));
    jump_at(&Staged { ground: Some(7.0) }, UNTURNED, 1.0, &mut state);
    assert_eq!((state.position, state.orientation), found);
    assert_eq!(state.position, Some(Vec3::new(0.5, 0.5, 2.0)));
}

/// The slot +0x20 is ActionJumpToPlace's: actions of other kinds starting at 0 change nothing through it (a stage
/// camera is not placed, a track does not move its actor), and a jump among them is recorded by its own index.
#[test]
fn action_jump_to_place_on_bind_0x007cd3c0_moves_nothing_for_another_kind() {
    let others = vec![
        action(ActionKind::MoveSpline, 10, 0.0, 4.0),
        action(ActionKind::Rotate, 10, 0.0, 4.0),
        action(ActionKind::JumpToCamera, 10, 0.0, 4.0),
        action(ActionKind::CameraFov, 10, 0.0, 4.0),
    ];
    let mut state = ActorState::default();
    bound_with(&Staged { ground: Some(2.0) }, others.clone(), &mut state);
    assert_eq!(state.position, None);
    assert_eq!(state.orientation, None);
    assert_eq!(state.fov, None);
    assert!(state.jumps.is_empty());
    let mut mixed = others;
    mixed.insert(1, jump_from(0.0));
    let mut state = ActorState::default();
    bound_with(&Staged { ground: Some(2.0) }, mixed, &mut state);
    assert!(jumped_to_a(&state, 1));
    assert_eq!(state.jumps.len(), 1);
    assert_eq!(state.fov, None);
}

/// 0x007DC851 (`SnapToWalkmesh` 0x007DA4F0): the place is put on the ground where a trace meets it, and left where
/// it is where neither does.
#[test]
fn action_jump_to_place_update_0x007dc720_snaps_where_ground_is_met() {
    let mut snapped = ActorState::default();
    jump_at(&Staged { ground: Some(2.0) }, UNTURNED, 1.0, &mut snapped);
    assert_eq!(snapped.position, Some(Vec3::new(0.5, 0.5, 2.0)));
    let mut unsnapped = ActorState::default();
    jump_at(&Staged { ground: None }, UNTURNED, 1.0, &mut unsnapped);
    assert_eq!(unsnapped.position, Some(Vec3::new(0.5, 0.5, 0.0)));
}

/// 0x007DC863: each update puts the model at the place (`SetModelPlace` 0x007CF450), so its light subset is the
/// cell's there, and the turn is the place's turned by the stage (0x007DC874).
#[test]
fn action_jump_to_place_update_0x007dc720_places_the_model_and_turns_it() {
    let mut state = ActorState::default();
    jump_at(&Staged { ground: None }, UNTURNED, 1.0, &mut state);
    assert_eq!(state.subset.held, Some(4));
    let turn = state.orientation.expect("the jump turns the actor");
    assert!(same_turn(turn, Quat::from_rotation_z(FRAC_PI_2)), "{turn:?}");
}

/// 0x007DC835..0x007DC847 and 0x007DC874: on a turned stage a place found is turned by the stage and moved by its
/// place, and its turn has the stage's on the left; a place not found is the origin through the stage (the stage's
/// place), its turn the stage's alone.
#[test]
fn action_jump_to_place_update_0x007dc720_places_through_a_turned_stage() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let own = Quat::from_rotation_x(0.5);
    let places = |tag: &str| (tag == "a").then_some((Vec3::new(1.0, 0.0, 0.0), own));
    let s = Vec3::new(10.0, 0.0, 3.0);
    let (at, turn) = jump_to_place_pose(true, places, "a", "", s, quarter, |p| p);
    assert!(near(at, Vec3::new(10.0, 1.0, 3.0)), "{at:?}");
    assert!(same_turn(turn, quarter * own), "{turn:?}");
    assert!(!same_turn(turn, own * quarter), "{turn:?}");
    let (missing, unturned) = jump_to_place_pose(true, places, "none", "", s, quarter, |p| p);
    assert_eq!(missing, s);
    assert!(same_turn(unturned, quarter), "{unturned:?}");
}

/// 0x007DC78A to 0x007DC851: a place not found skips the look-at (though one of that tag is there) and is still
/// snapped, the snap asked at the stage's own place; a place found is snapped where the stage puts it, not where
/// the file has it.
#[test]
fn action_jump_to_place_update_0x007dc720_snaps_the_world_place_found_or_not() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let places = |tag: &str| match tag {
        "a" => Some((Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)),
        "b" => Some((Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY)),
        _ => None,
    };
    let s = Vec3::new(10.0, 0.0, 3.0);
    let lift = |p: Vec3| Vec3::new(p.x, p.y, p.z + p.x + 100.0 * p.y);
    let (missing, turn) = jump_to_place_pose(true, places, "none", "b", s, quarter, lift);
    assert!(near(missing, Vec3::new(10.0, 0.0, 13.0)), "{missing:?}");
    assert!(same_turn(turn, quarter), "{turn:?}");
    let (found, _) = jump_to_place_pose(true, places, "a", "", s, quarter, lift);
    assert!(near(found, Vec3::new(10.0, 1.0, 113.0)), "{found:?}");
}

/// `GetPlacePose` (0x007D1D40) copies the file's quaternion as it is (0x007D1DDA..0x007D1DF2) and the jump hands it
/// on: a quaternion not of unit length is not normalised.
#[test]
fn action_jump_to_place_update_0x007dc720_takes_the_places_turn_as_stored() {
    let raw = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
    let (_, turn) = jump_to_place_pose(
        true,
        |_| Some((Vec3::ZERO, raw)),
        "a",
        "",
        Vec3::ZERO,
        Quat::IDENTITY,
        |p| p,
    );
    assert_eq!(turn.to_array(), [0.0, 0.0, 0.0, 2.0]);
}

/// 0x007DC7E6..0x007DC81A: a look-at place found replaces the turn by the yaw about z of `ToAngle` (0x004EE570) of
/// the look-at less the place, both as the file has them: along +x is -90 degrees. The stage then turns it on the
/// left.
#[test]
fn action_jump_to_place_update_0x007dc720_faces_the_look_at_by_its_file_offset() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let places = |tag: &str| match tag {
        "a" => Some((Vec3::new(1.0, 1.0, 0.0), Quat::from_rotation_x(0.5))),
        "b" => Some((Vec3::new(4.0, 1.0, 0.0), Quat::IDENTITY)),
        _ => None,
    };
    let (_, turn) = jump_to_place_pose(true, places, "a", "b", Vec3::ZERO, quarter, |p| p);
    let yaw = Quat::from_rotation_z(-FRAC_PI_2);
    assert!(same_turn(turn, quarter * yaw), "{turn:?}");
    assert!(
        near(turn.rotate(Vec3::Y), Vec3::Y),
        "the stage's quarter on the file's -90: {turn:?}"
    );
}

/// 0x007DC790 and 0x007DC7CC: a look-at named but not found, or none named, leaves the place's own turn.
#[test]
fn action_jump_to_place_update_0x007dc720_keeps_its_turn_without_a_look_at_found() {
    let own = Quat::from_rotation_z(1.0);
    let places = |tag: &str| (tag == "a").then_some((Vec3::ZERO, own));
    let (_, missing) = jump_to_place_pose(true, places, "a", "nowhere", Vec3::ZERO, Quat::IDENTITY, |p| p);
    assert!(same_turn(missing, own), "{missing:?}");
    let (_, none) = jump_to_place_pose(true, places, "a", "", Vec3::ZERO, Quat::IDENTITY, |p| p);
    assert!(same_turn(none, own), "{none:?}");
}
