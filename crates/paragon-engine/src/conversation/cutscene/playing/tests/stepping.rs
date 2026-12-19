use super::*;
use crate::conversation::cutscene::HEADTRACKING;

/// Fixture: an actor with no transition delay written.
const NO_DELAY: f32 = 0.0;

/// `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D0B): a follower pose's end, the transition's start plus its
/// length, is a step time; an actor whose start is 0 gives its length alone.
#[test]
fn collect_step_times_0x007d8b00_adds_the_follower_pose_end() {
    let acted = |start: f32| {
        [Acted {
            state: step::ActorState {
                pose: paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer {
                    start,
                    length: POSE_LENGTH,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }]
    };
    // The action's type does not enter the step's times.
    let cut = cut_of(
        CUT_RUN_TIME,
        vec![Actor {
            pose: Some(1),
            actions: vec![timed(blank_kind(POSITION), ACTION_START, ACTION_STOP)],
            ..blank_actor()
        }],
    );
    let end = POSE_START + POSE_LENGTH;
    assert_eq!(
        step_times(&cut, &acted(POSE_START), f32::NEG_INFINITY, STEP_END),
        [ACTION_START, ACTION_STOP, end, STEP_END]
    );
    assert_eq!(
        step_times(&cut, &acted(NO_DELAY), f32::NEG_INFINITY, STEP_END),
        [ACTION_START, ACTION_STOP, POSE_LENGTH, STEP_END]
    );
}

/// `Actor::CollectStepTimes` (0x007D8B00): the pose end's test sits inside the loop over the actor's actions
/// (0x007D8CED, reached once per action), so an actor with a pose and no action adds no pose end.
#[test]
fn collect_step_times_0x007d8b00_an_actor_with_no_action_adds_no_pose_end() {
    let acted = [Acted {
        state: step::ActorState {
            pose: paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer {
                start: POSE_START,
                length: POSE_LENGTH,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    }];
    let cut = cut_of(
        CUT_RUN_TIME,
        vec![Actor {
            pose: Some(1),
            transition_delay: POSE_START,
            ..blank_actor()
        }],
    );
    assert_eq!(step_times(&cut, &acted, f32::NEG_INFINITY, STEP_END), [STEP_END]);
}

/// `Curve::SlopeAt` (0x007D2760) and OrientationFollowsCurve (0x007CFD60): the heading of a track's velocity, kept
/// after the action's stop.
#[test]
fn an_actor_follows_its_track_heading() {
    let mut bezier = vertex(0.0, 0.0, 0);
    bezier.control1 = [1.0, 10.0];
    bezier.control2 = [2.0, 20.0];
    let curve = |keys: Vec<Key>| curve_of(0.0, keys);
    // Under two vertices: none. Linear: rise over span. Step and clamped ends: the first segment's, the last's.
    assert_eq!(slope_at(&curve(vec![vertex(0.0, 5.0, 1)]), 0.5), 0.0);
    let linear = curve(vec![vertex(0.0, 0.0, 1), vertex(2.0, 8.0, 2), vertex(4.0, 8.0, 1)]);
    assert!((slope_at(&linear, 1.0) - 4.0).abs() < 1e-5);
    assert_eq!(slope_at(&linear, 3.0), 0.0);
    assert!((slope_at(&linear, -5.0) - 4.0).abs() < 1e-5);
    // A Bezier on the straight line of slope 10 has it throughout.
    let line = curve(vec![bezier, vertex(3.0, 30.0, 1)]);
    assert!((slope_at(&line, 1.5) - 10.0).abs() < 1e-2);
    // A track going along +x turns its actor to -90 degrees (0 along +y, counter-clockwise), on the stage's frame.
    let stage = (Vec3::ZERO, Quat::from_rotation_z(0.5));
    let wanted = Quat::from_rotation_z(0.5 - std::f32::consts::FRAC_PI_2) * Vec3::Y;
    assert!((heading_turn(Vec3::new(1.0, 0.0, 0.0), stage) * Vec3::Y - wanted).length() < 1e-5);
    // As a step does it: the velocity the track stored at each update, the turn kept after both stop.
    let track = |stop: f32, category: u8| Action {
        stop,
        category,
        curves: vec![
            curve(vec![vertex(0.0, 0.0, 1), vertex(10.0, 10.0, 1)]),
            curve(vec![]),
            curve(vec![]),
        ],
        ..action_of(POSITION)
    };
    let follows = |stop: f32, category: u8| Action {
        stop,
        category,
        ..action_of(ORIENTATION_FOLLOWS_CURVE)
    };
    // The follower is listed first and has the higher category: it still runs after the track.
    let cut = cut_of(10.0, vec![unturned(vec![follows(4.0, 10), track(4.0, 0)])]);
    let mut playing = Playing::new("t".into(), cut, stage, None);
    for t in [2.0, 9.0] {
        playing.run_to(t);
        let turned = playing.actors[0].orientation.glam().expect("turned") * Vec3::Y;
        assert!((turned - wanted).length() < 1e-5, "at {t}");
    }
}

/// A camera listed before its moving target still sees the target's latest substep position.
#[test]
fn a_camera_tracks_the_position_its_target_just_updated() {
    let camera = Actor {
        id: 1,
        camera_target: Some(2),
        origin_position: [0.0, -1.0, 0.0],
        ..unturned(vec![])
    };
    let target = Actor {
        id: 2,
        ..unturned(vec![Action {
            stop: 4.0,
            curves: vec![
                curve_of(0.0, vec![vertex(0.0, 0.0, 1), vertex(4.0, 4.0, 1)]),
                base(2.0),
                base(0.0),
            ],
            ..action_of(POSITION)
        }])
    };
    let mut playing = play(cut_of(4.0, vec![camera, target]));
    assert_eq!(playing.step_order, [1, 0]);
    for t in [0.0, 1.0, 3.0] {
        playing.run_to(t);
        let forward = playing.actors[0].orientation.glam().unwrap() * Vec3::Y;
        let expected = Vec3::new(t, 3.0, 0.0).normalize();
        assert!(forward.abs_diff_eq(expected, 1e-5), "camera at {t}");
    }
}

/// The step's times (0x007DD4C0) and the order an actor's actions run in (0x007DA1E0): the action vector's own
/// order, which the exe never sorts (the file lists them by category, so the track, category 0, precedes the jump,
/// category 10), and a jump that stops after its track has stopped keeps its own pose, where a replay of every
/// action would fall back to the track's.
#[test]
fn a_step_runs_the_live_actions_through_each_start_and_stop_by_category() {
    // The jump's place is the stage file's (`ActionJumpToPlace::Update` 0x007DC720: without a file the
    // constructor's origin stands, 0x007DC580).
    /// Fixture: the stage place `spot`'s position.
    const SPOT: [f32; 3] = [7.0, 8.0, 9.0];

    /// Fixture: the track's start.
    const TRACK_STARTS: f32 = 0.0;
    /// Fixture: the track's stop.
    const TRACK_STOPS: f32 = 2.0;
    /// Fixture: the jump's start, inside the track.
    const JUMP_STARTS: f32 = 1.0;
    /// Fixture: the jump's stop, after the track's.
    const JUMP_STOPS: f32 = 5.0;
    /// Fixture: a step's end after the track's stop and before the jump's.
    const TRACK_STOPS_AFTER: f32 = 3.0;
    let track = Action {
        start: TRACK_STARTS,
        stop: TRACK_STOPS,
        curves: vec![base(1.0), base(0.0), base(0.0)],
        ..action_of(POSITION)
    };
    let jump = Action {
        start: JUMP_STARTS,
        stop: JUMP_STOPS,
        category: 10,
        ..blank_action(jump_to_place("spot"))
    };
    let cut = cut_of(
        10.0,
        vec![Actor {
            actions: vec![track, jump],
            origin_orientation: IDENTITY_TURN,
            final_position: [7.0, 8.0, 9.0],
            final_orientation: IDENTITY_TURN,
            ..blank_actor()
        }],
    );
    assert_eq!(
        step_times(&cut, &[], f32::NEG_INFINITY, TRACK_STOPS_AFTER),
        [TRACK_STARTS, JUMP_STARTS, TRACK_STOPS, TRACK_STOPS_AFTER]
    );
    // A start on the step before is taken again (`prev <= start`, 0x007D8B5C).
    assert_eq!(
        step_times(&cut, &[], JUMP_STARTS, JUMP_STOPS),
        [JUMP_STARTS, TRACK_STOPS, JUMP_STOPS]
    );
    let mut playing = play(cut);
    playing.stage_file = Some(Stage {
        places: vec![stage_place("spot", SPOT, "")],
        cameras: vec![],
    });
    // At 0.5 only the track is live; at 1.5 both, the jump (category 10) last; at 3.0 the track has stopped.
    playing.run_to(0.5);
    assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(1.0, 0.0, 0.0)));
    playing.run_to(1.5);
    assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
    playing.run_to(3.0);
    assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
}

#[test]
fn a_track_places_and_turns_through_its_origin_and_the_stage() {
    let actor = Actor {
        origin_position: [1.0, 0.0, 0.0],
        origin_orientation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
        ..blank_actor()
    };
    let track = Action {
        curves: vec![base(0.0), base(2.0), base(0.0)],
        ..action_of(POSITION)
    };
    // The origin turned a quarter about z: its +y is the world's -x.
    let p = position_at(&actor, &track, 0.0, (Vec3::ZERO, Quat::IDENTITY));
    assert!((p - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
    let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(std::f32::consts::PI));
    let p = position_at(&actor, &track, 0.0, stage);
    assert!((p - Vec3::new(11.0, 0.0, 0.0)).length() < 1e-5);
    // Yaw 90 about z then nothing: +y looks along -x.
    let turn = Action {
        curves: vec![base(90.0), base(0.0), base(0.0)],
        ..action_of(ORIENTATION)
    };
    let still = blank_actor();
    let q = orientation_at(&still, &turn, 0.0, (Vec3::ZERO, Quat::IDENTITY));
    assert!((q * Vec3::Y - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
}

/// `Actor::CollectStepTimes` (0x007D8B00, `CMP [EAX + 0x94], 0x5` / `JNZ` at 0x007D8D57): the 1/30 s grid is added
/// only in the player's state 5, which no caller enters: a step over a head tracking adds none.
#[test]
fn a_step_over_a_head_tracking_adds_no_substeps() {
    let cut = cut_of(
        0.0,
        vec![Actor {
            id: 1,
            actions: vec![timed(blank_kind(HEADTRACKING), 0.0, 1.0)],
            ..blank_actor()
        }],
    );
    let acted = [Acted::default()];
    assert_eq!(step_times(&cut, &acted, 0.1, 0.2), [0.2]);
}

/// `ApplyGadStep` (0x007D92E0) samples a clip's travel at the time into the clip: the cut's clock less the action's
/// start, the first key before it; an action of another type has no travel.
#[test]
fn apply_gad_step_0x007d92e0_samples_the_travel_since_the_action_started() {
    /// Fixture: the action's start on the cut's clock.
    const START: f32 = 10.0;
    let half = std::f32::consts::FRAC_PI_4;
    let quarter_about_y = [0.0, half.sin(), 0.0, half.cos()];
    let eighth = std::f32::consts::FRAC_PI_8;
    let eighth_about_y = [0.0, eighth.sin(), 0.0, eighth.cos()];
    let [qx, qy, qz, qw] = quarter_about_y;
    let x = timed(
        Kind::PlayAnimation(PlayAnimation {
            gad_positions: position_keys(&[0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 6.0]),
            gad_orientations: orientation_keys(&[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, qx, qy, qz, qw]),
            ..blank_animation()
        }),
        START,
        0.0,
    );
    let near = |got: &[f32], want: &[f32]| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-5);
    let (position, orientation) = travel_at(&x, START + 0.5);
    assert!(
        near(&position.expect("position keys"), &[1.0, 2.0, 3.0]),
        "{position:?}"
    );
    assert!(
        near(&orientation.expect("orientation keys"), &eighth_about_y),
        "{orientation:?}"
    );
    let (position, orientation) = travel_at(&x, START - 1.0);
    assert!(
        near(&position.expect("position keys"), &[0.0, 0.0, 0.0]),
        "{position:?}"
    );
    assert!(
        near(&orientation.expect("orientation keys"), &IDENTITY_TURN),
        "{orientation:?}"
    );
    assert_eq!(travel_at(&action_of(POSITION), START), (None, None));
}

/// The action update visits the start and stop even when the final pose has moved on.
/// A seek can hit a mark exactly. It doesn't fire every earlier mark of an offset clip.
#[test]
fn cutscene_bursts_use_each_live_substep_including_the_stop() {
    use crate::conversation::cutscene::actor::VfxClip;
    use paragon_assets::ClipEvent;

    let action = timed(
        Kind::PlayAnimation(PlayAnimation {
            speed: 1.0,
            start_offset: 0.5,
            ..blank_animation()
        }),
        1.0,
        1.25,
    );
    let mut playing = play(cut_of(2.0, vec![unturned(vec![action])]));
    let event = |time, name: &str| ClipEvent {
        time,
        text: name.into(),
        ..default()
    };
    playing.actors[0].vfx_clips.insert(
        0,
        VfxClip {
            file: "impact.ani".into(),
            events: [
                event(0.0, "stale"),
                event(0.5, "first"),
                event(0.5, ""),
                event(0.7, "last"),
                event(0.75, "past cap"),
            ]
            .into(),
        },
    );
    playing.step_to(1.5, 0.875, false, &default(), None, None);
    assert_eq!(std::mem::take(&mut playing.actors[0].bursts), ["first", "last"]);
    playing.step_to(1.75, 1.5, true, &default(), None, None);
    assert!(playing.actors[0].bursts.is_empty());

    playing.step_to(1.0, 1.0, false, &default(), None, None);
    assert_eq!(playing.actors[0].bursts, ["first"]);
}
