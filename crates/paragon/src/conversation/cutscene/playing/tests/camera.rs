use super::*;

/// 0x007DEB9F: a stage with no camera of the action's tag (`GetCameraPose` false) puts no pose.
#[test]
fn place_stage_camera_0x007deaf0_puts_no_pose_where_the_stage_lacks_the_camera() {
    let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
    camera.tag = "other".into();
    assert!(place_stage_camera_pose(turned_stage(), camera, &[], &[]).is_none());
}

/// 0x007DEBBE..0x007DEBD4: the position is the stage's plus the camera's turned by the stage's orientation.
#[test]
fn place_stage_camera_0x007deaf0_puts_the_camera_at_the_stage_place_plus_its_turned_position() {
    let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
        .expect("the stage's camera");
    // A quarter about z takes +x to +y.
    assert!(
        pose.position.glam().abs_diff_eq(Vec3::new(10.0, 3.0, 3.0), 1e-5),
        "{:?}",
        pose.position
    );
}

/// 0x007DEBED: the orientation is the stage's times the camera's, the stage's on the left.
#[test]
fn place_stage_camera_0x007deaf0_turns_the_camera_by_the_stage_on_the_left() {
    let own = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let stage = turned_stage();
    let pose = place_stage_camera_pose(stage, stage_cam([0.0; 3], own), &[], &[]).expect("the stage's camera");
    let turn = pose.orientation.glam();
    let expected = stage.1 * own;
    assert!(
        turn.abs_diff_eq(expected, 1e-5) || turn.abs_diff_eq(-expected, 1e-5),
        "{turn:?}"
    );
    let other = own * stage.1;
    assert!(
        !turn.abs_diff_eq(other, 1e-3) && !turn.abs_diff_eq(-other, 1e-3),
        "the order matters here"
    );
}

/// `GetCameraPose`'s fov out (+0x58): the camera's own field of view, untouched by the stage.
#[test]
fn place_stage_camera_0x007deaf0_keeps_the_cameras_own_field_of_view() {
    let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
        .expect("the stage's camera");
    assert_eq!(pose.fov, Some(35.0));
}

/// 0x007DEC0C..0x007DEC25: LookingAtType 2 pitches the stage-placed pose (`ApplyLookAtPitch` 0x007DE220),
/// LookingFrom the place A, LookingAt the place B.
#[test]
fn place_stage_camera_0x007deaf0_pitches_the_stage_placed_pose_from_looking_from_to_looking_at() {
    let stage = turned_stage();
    let camera = pitching_cam();
    // Actor 1 jumped to A (3.5 m tall), actor 2 to B (the default 1.75).
    let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
    let pose = place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
    let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
    let world = |p: [f32; 3]| (stage.0 + stage.1 * Vec3::from_array(p)).core();
    let (position, orientation) = paragon_core::conversation::cutscene::actions::apply_look_at_pitch(
        placed.core(),
        turn.core(),
        &paragon_core::conversation::cutscene::actions::PitchPlaces {
            height_a: 3.5,
            ground_delta_a: 0.0,
            ground_delta_b: 0.0,
            height_b: DEFAULT_HEIGHT,
            place_a: world(PLACE_A),
            place_b: world(PLACE_B),
        },
    );
    assert!(
        pose.position.glam().abs_diff_eq(position.glam(), 1e-4),
        "{:?}",
        pose.position
    );
    let got = pose.orientation.glam();
    assert!(got.abs_diff_eq(orientation.glam(), 1e-4) || got.abs_diff_eq(-orientation.glam(), 1e-4));
    // The pitch did move it: A's height lifts the camera off the stage's pose.
    assert!((pose.position.glam().z - placed.z).abs() > 0.1, "{:?}", pose.position);
    assert!(!got.abs_diff_eq(turn, 1e-3) && !got.abs_diff_eq(-turn, 1e-3), "pitched");
}

/// `ApplyLookAtPitch` 0x007DE220 (0x007DE26C, 0x007DE274): with no actor jumped to either place, A or B, it does
/// nothing and the pose stays the stage-placed one.
#[test]
fn apply_look_at_pitch_0x007de220_without_an_actor_at_either_place_leaves_the_pose() {
    let stage = turned_stage();
    let camera = pitching_cam();
    let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
    for jumps in [&[("a", 0.0)][..], &[("b", 0.0)][..]] {
        let heights = [DEFAULT_HEIGHT, 3.5];
        let pose = place_stage_camera_pose(stage, camera.clone(), jumps, &heights).expect("the stage's camera");
        assert!(
            pose.position.glam().abs_diff_eq(placed, 1e-4),
            "{jumps:?}: {:?}",
            pose.position
        );
        let got = pose.orientation.glam();
        assert!(
            got.abs_diff_eq(turn, 1e-4) || got.abs_diff_eq(-turn, 1e-4),
            "{jumps:?}: {got:?}"
        );
    }
}

/// `ApplyLookAtPitch` 0x007DE220 (0x007DE2E3..0x007DE329): each place is taken in the world, the stage's position
/// plus the stage-local place turned by the stage's orientation. Place A (0, 4, 0) of a stage at z 3 is at z 3, so
/// a camera at z 4.5 is 1.5 over it, and an actor of twice 1.75 lifts it by 1.5 to 6; over the local z of 0 it
/// would come to 9. The pose is the one core's rule gives for the two places put by `set_stage_place`.
#[test]
fn apply_look_at_pitch_0x007de220_takes_each_place_in_the_world_by_the_stages_pose() {
    let stage = turned_stage();
    let camera = pitching_cam();
    let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
    let pose = place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
    assert!((pose.position.z - 6.0).abs() < 1e-4, "{:?}", pose.position);
    let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
    let world = |p: [f32; 3]| {
        paragon_core::conversation::cutscene::actor::set_stage_place(
            Vec3::from_array(p).core(),
            stage.0.core(),
            stage.1.core(),
        )
    };
    let places = paragon_core::conversation::cutscene::actions::PitchPlaces {
        height_a: 3.5,
        ground_delta_a: 0.0,
        ground_delta_b: 0.0,
        height_b: DEFAULT_HEIGHT,
        place_a: world(PLACE_A),
        place_b: world(PLACE_B),
    };
    let (_, in_world) =
        paragon_core::conversation::cutscene::actions::apply_look_at_pitch(placed.core(), turn.core(), &places);
    let got = pose.orientation.glam();
    assert!(
        got.abs_diff_eq(in_world.glam(), 1e-4) || got.abs_diff_eq(-in_world.glam(), 1e-4),
        "{got:?}"
    );
    // With the places left in the stage's frame the turn is another.
    let local = paragon_core::conversation::cutscene::actions::PitchPlaces {
        place_a: Vec3::from_array(PLACE_A).core(),
        place_b: Vec3::from_array(PLACE_B).core(),
        ..places
    };
    let (_, in_stage) =
        paragon_core::conversation::cutscene::actions::apply_look_at_pitch(placed.core(), turn.core(), &local);
    assert!(
        !got.abs_diff_eq(in_stage.glam(), 1e-3) && !got.abs_diff_eq(-in_stage.glam(), 1e-3),
        "{got:?}"
    );
}

/// The heights of the stage camera tests' actors, by id: actor 1 at A 1 m over the 1.75 the look-at counts from,
/// actor 2 at B 2 m over.
fn two_actors_heights() -> [f32; 3] {
    use paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT;
    [DEFAULT_HEIGHT, LOOK_AT_HEIGHT + 1.0, LOOK_AT_HEIGHT + 2.0]
}

/// 0x007DEC2C..0x007DEC47: LookingAtType 1 and 3 lift the stage-placed pose by `ApplyLookAtHeight` (0x007DE060),
/// the primary LookingAt then the secondaries; the orientation stays the stage's.
#[test]
fn place_stage_camera_0x007deaf0_lifts_types_1_and_3_from_the_stage_placed_pose() {
    let stage = turned_stage();
    let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
    let heights = two_actors_heights();
    let pose_of = |kind: u8, second: &str| {
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.looking_at_type = kind;
        camera.looking_at_primary = "a".into();
        camera.looking_at_secondary = second.into();
        place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera")
    };
    let lifted = |kind: u8, second: &str, by: f32| {
        let pose = pose_of(kind, second);
        assert!(
            pose.position.glam().abs_diff_eq(placed + Vec3::Z * by, 1e-5),
            "type {kind} {second:?}: {:?}",
            pose.position
        );
        let got = pose.orientation.glam();
        assert!(
            got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
            "type {kind}: {got:?}"
        );
    };
    // Type 1 counts the actor's height over 1.75; averaged with the secondary's.
    lifted(1, "", 1.0);
    lifted(1, "b", 1.5);
    // Type 3 counts the ground alone, none here.
    lifted(3, "b", 0.0);
}

/// 0x007DEC34: any other LookingAtType leaves the stage-placed pose as it is.
#[test]
fn place_stage_camera_0x007deaf0_leaves_other_looking_at_types_at_the_stage_placed_pose() {
    let stage = turned_stage();
    let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
    let heights = two_actors_heights();
    for kind in [0u8, 4] {
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.looking_at_type = kind;
        camera.looking_from = "a".into();
        camera.looking_at_primary = "b".into();
        let pose =
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
        assert!(
            pose.position.glam().abs_diff_eq(placed, 1e-5),
            "type {kind}: {:?}",
            pose.position
        );
        let got = pose.orientation.glam();
        assert!(
            got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
            "type {kind}: {got:?}"
        );
    }
}

/// The look-at's actors are found at the camera action's start (`ApplyLookAtHeight`'s `FindActorJumpedToPlaceAt`
/// with the action's +0x4): an actor whose jump begins later counts for nothing.
#[test]
fn place_stage_camera_0x007deaf0_looks_for_the_actors_at_the_camera_actions_start() {
    let stage = turned_stage();
    let (placed, _) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
    let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
    camera.looking_at_type = 1;
    camera.looking_at_primary = "a".into();
    let heights = [
        DEFAULT_HEIGHT,
        paragon_core::conversation::cutscene::actor::LOOK_AT_HEIGHT + 1.0,
    ];
    let pose = place_stage_camera_pose(stage, camera, &[("a", 2.0)], &heights).expect("the stage's camera");
    assert!(pose.position.glam().abs_diff_eq(placed, 1e-5), "{:?}", pose.position);
}

/// The field of view of the stage camera `ActionJumpToCamera::Update` (0x007DF2F0) finds for actor 0's JumpToCamera
/// `action`, through the host's public `stage_camera`; none where none is found. The stage's cameras are "own" (fov
/// 10), "cam_a" (20) and "cam_b" (30); its place "a" defaults to cam_a, "b" to cam_b, "bare" to none. `henchman` is
/// actor 1's actions, the cut's henchman actor, where given; `file` false gives the cut no stage file.
fn jump_to_camera_fov(action: Action, henchman: Option<Vec<Action>>, file: bool) -> Option<f32> {
    let mut actors = vec![Actor {
        id: 1,
        actions: vec![action],
        ..blank_actor()
    }];
    let henchman_at = henchman.map(|actions| {
        actors.push(Actor {
            id: 2,
            actions,
            ..blank_actor()
        });
        1
    });
    let cut = cut_of(0.0, actors);
    let camera = |tag: &str, fov: f32| Camera {
        tag: tag.into(),
        fov,
        ..stage_cam([0.0; 3], Quat::IDENTITY)
    };
    let stage = Stage {
        places: vec![
            stage_place("a", [0.0; 3], "cam_a"),
            stage_place("b", [0.0; 3], "cam_b"),
            stage_place("bare", [0.0; 3], ""),
        ],
        cameras: vec![camera("own", 10.0), camera("cam_a", 20.0), camera("cam_b", 30.0)],
    };
    let order: Vec<usize> = (0..cut.actors.len()).collect();
    let random = std::cell::Cell::new(paragon_core::random::Randoms::default());
    let host = StepHost {
        stage_file: file.then_some(&stage),
        henchman: henchman_at,
        order: &order,
        ..test_host(&cut, &random)
    };
    step::Host::stage_camera(&host, 0, 0).and_then(|pose| pose.fov)
}

/// `ActionJumpToCamera::Update` (0x007DF2F0) finding its stage camera, a row a rule: the action's tag, its
/// StageCameraDefault (+0x44) and henchman (+0x45) flags, the henchman actor's JumpToPlace tags (none for no
/// henchman actor), whether the cut has a stage file, and the field of view of the camera found
/// ([`jump_to_camera_fov`]).
#[test]
fn action_jump_to_camera_update_0x007df2f0_finds_its_camera_by_its_flags() {
    type Row = (
        &'static str,
        bool,
        bool,
        Option<&'static [&'static str]>,
        bool,
        Option<f32>,
    );
    let rows: [(&str, Row); 13] = [
        // 0x007DF331..0x007DF359: without a stage file nothing is looked for, even a tag the stage would have.
        ("a stage file", ("own", false, false, None, true, Some(10.0))),
        ("no stage file", ("own", false, false, None, false, None)),
        // `PlaceStageCamera` (0x007DEAF0) places nothing where the stage has no camera of the tag.
        ("a camera the stage lacks", ("nowhere", false, false, None, true, None)),
        // 0x007DF415..0x007DF419: with neither flag the camera is the action's own tag, even one that names a
        // place.
        ("neither flag, a place's tag", ("a", false, false, None, true, None)),
        // 0x007DF430: StageCameraDefault takes the default camera of the place its tag names
        // (`GetPlaceDefaultCamera` 0x007D1E10), "" where no place has the tag or the place names none.
        ("the default flag, place a", ("a", true, false, None, true, Some(20.0))),
        ("the default flag, place b", ("b", true, false, None, true, Some(30.0))),
        ("the default flag, no place", ("own", true, false, None, true, None)),
        (
            "the default flag, a place naming none",
            ("bare", true, false, None, true, None),
        ),
        // 0x007DF3B1, 0x007DF3EA: the henchman flag takes the default camera of the place the henchman actor's
        // first JumpToPlace names, not a later one's, and not the action's own tag.
        (
            "the henchman's first place",
            ("own", false, true, Some(&["b", "a"]), true, Some(30.0)),
        ),
        // 0x007DF3C5: a henchman actor with no JumpToPlace leaves the action's own tag.
        (
            "a henchman with no place",
            ("own", false, true, Some(&[]), true, Some(10.0)),
        ),
        // 0x007DF406: the henchman flag with no henchman actor (+0x22C null) is the empty tag, no camera; the
        // henchman flag is read before the default flag, so it wins where both are set.
        ("the henchman flag, no henchman", ("own", false, true, None, true, None)),
        ("both flags, no henchman", ("a", true, true, None, true, None)),
        (
            "both flags, a henchman",
            ("a", true, true, Some(&["b"]), true, Some(30.0)),
        ),
    ];
    for (case, (tag, default_flag, henchman_flag, places, file, fov)) in rows {
        let jump = timed(
            Kind::JumpToCamera(camera_jump(tag, default_flag, henchman_flag)),
            0.0,
            1.0,
        );
        let henchman = places.map(|tags| tags.iter().map(|t| timed(jump_to_place(t), 0.0, 1.0)).collect());
        assert_eq!(jump_to_camera_fov(jump, henchman, file), fov, "{case}");
    }
}
