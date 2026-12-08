//! Contracts of the cutscene player through core's public API.

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actions::LookPlace;
use crate::conversation::cutscene::actions::PitchPlaces;
use crate::conversation::cutscene::actions::action_speak_line_update;
use crate::conversation::cutscene::actions::apply_look_at_height;
use crate::conversation::cutscene::actions::apply_look_at_pitch;
use crate::conversation::cutscene::actions::first_run_starts;
use crate::conversation::cutscene::actions::make_active_camera;
use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
use crate::conversation::cutscene::actor::get_height;
use crate::conversation::cutscene::actor_list::HENCHMAN_TARGET;
use crate::conversation::cutscene::actor_list::actor_dependencies;
use crate::conversation::cutscene::tests_support::Act;
use crate::conversation::cutscene::tests_support::BYSTANDER;
use crate::conversation::cutscene::tests_support::HENCHMAN;
use crate::conversation::cutscene::tests_support::OTHER_KIND;
use crate::conversation::cutscene::tests_support::act;
use crate::conversation::cutscene::tests_support::apply;
use crate::conversation::cutscene::tests_support::look;
use crate::math::Quat;
use crate::math::Vec3;

/// `ActionSpeakLine::Update` (0x007CF840): the text its first run hands `SetSubtitle` (CALL 0x007CFA94) is the
/// line's (`LocString::GetText` of +0x70, 0x007CFA32), empty for a line with no string reference.
#[test]
fn action_speak_line_update_0x007cf840_gives_the_subtitle_the_lines_text() {
    assert_eq!(action_speak_line_update(321), Some(321));
    // No string reference: the empty text, which shows nothing in place of the line before.
    assert_eq!(action_speak_line_update(u32::MAX), None);
}

/// ActionSpeakLine::Update 0x007CF840 (0x007CF877..0x007CF8B1) and ActionAnimateFace::Update 0x007CE9A0
/// (0x007CE9B3, 0x007CE9C8, 0x007CE9DA): the voice starts, and the face begins, only at a run within 0.001 s of the
/// action's start that follows one at or before it; any later run takes the seek path, which never acts (the
/// player's state 5, 0x007CEA56), so a line or a face first run late never plays. The window's edges: `local` is
/// held as a float and compared as a double with 0.001 (FCOM at 0x007CE9A5, JP at 0x007CE9B3), so a local of 0.001
/// f32 (just above the double) is outside it; `local - dt` of exactly zero is inside it (TEST AH, 0x41 at
/// 0x007CE9C5 takes equality as at or below), a hair above is not.
#[test]
fn a_line_or_a_face_starts_only_at_its_first_run() {
    for (local, dt, starts, case) in [
        (0.0, 0.033, true, "the run at the action's start"),
        (0.0005, 0.033, true, "within 0.001 s of it"),
        (0.001, 0.033, false, "0.001 s in is too late"),
        (0.001, 0.001, false, "0.001 as a float is past the double 0.001"),
        (0.2, 0.033, false, "a first run later never plays"),
        (0.0005, 0.0001, false, "the run before was already inside the action"),
        (0.0009, 0.0009, true, "local - dt of zero is at the start"),
        (0.0009, 0.00045, false, "the run before already inside the action"),
        (0.0, 0.0, true, "a run of no time at the start"),
    ] {
        assert_eq!(first_run_starts(local, dt), starts, "{case}");
    }
}

/// Actor::Advance 0x007DA40F: with the step's flag clear (a seek) the actions whose slot 0x18 answers true
/// (0x00B232E0, 0x00B23608, 0x00B231F0, 0x00B232B8: AnimateFace, PlayMovie, Sound, SpeakLine) are not updated; the
/// base's answers false.
#[test]
fn actor_advance_skips_the_four_kinds_that_skip_when_seeking() {
    use crate::conversation::cutscene::actor::skips_when_seeking;
    let skipped: Vec<ActionKind> = ActionKind::ALL
        .into_iter()
        .filter(|k| skips_when_seeking(*k as u8))
        .collect();
    assert_eq!(
        skipped,
        [
            ActionKind::SpeakLine,
            ActionKind::Sound,
            ActionKind::PlayMovie,
            ActionKind::AnimateFace
        ]
    );
}

/// When a stage camera names secondary places, each shall be the text between spaces, an empty part left out, and a
/// backslash or a colon shall not cut a tag. [Stage::GetCameraPose 0x007D1EA0: the Split at 0x007D2117 with the
/// literal at 0x00AF0CA4; ECString::Split 0x004C4C20]
#[test]
fn a_stage_cameras_secondary_places_are_its_text_cut_at_spaces_alone() {
    use crate::conversation::cutscene::actions::look_at_seconds;
    let tags = |names: &'static str| look_at_seconds(names).collect::<Vec<_>>();
    assert_eq!(tags("a b"), ["a", "b"]);
    assert_eq!(tags(" a  b "), ["a", "b"], "empty parts are left out");
    assert_eq!(tags("a\\b c:d"), ["a\\b", "c:d"], "a backslash or a colon does not cut");
    assert!(tags("").is_empty());
}

/// A place with the ground `delta` that an actor of `height` jumped to, or none did.
fn look_place(delta: f32, height: Option<f32>) -> LookPlace {
    LookPlace {
        ground_delta: delta,
        actor_height: height,
    }
}

/// ApplyLookAtHeight 0x007DE060 (its loop 0x007DE0A0..0x007DE1B7): each place an actor jumped to adds its ground
/// delta and counts once (0x007DE0D1, 0x007DE1A1); the lift is the sum over the count (0x007DE1D1..0x007DE1DD).
#[test]
fn apply_look_at_height_0x007de060_averages_the_ground_deltas_of_the_places_counted() {
    let h = Some(LOOK_AT_HEIGHT);
    assert_eq!(apply_look_at_height(3, &[look_place(1.0, h), look_place(3.0, h)]), 2.0);
    assert_eq!(apply_look_at_height(3, &[look_place(-1.5, h)]), -1.5);
    assert_eq!(
        apply_look_at_height(3, &[look_place(1.0, h), look_place(2.0, h), look_place(6.0, h)]),
        3.0
    );
}

/// ApplyLookAtHeight 0x007DE060 (CMP [ECX],1 at 0x007DE0B3 and 0x007DE181, FSUB double [0x00AF7EF0]): only type 1
/// adds each counted actor's height less 1.75; type 3 takes the ground alone.
#[test]
fn apply_look_at_height_0x007de060_type_1_adds_the_actors_height_over_the_look_at_height() {
    let places = [
        look_place(1.0, Some(LOOK_AT_HEIGHT + 2.0)),
        look_place(3.0, Some(LOOK_AT_HEIGHT - 1.0)),
    ];
    assert_eq!(apply_look_at_height(1, &places), (1.0 + 2.0 + 3.0 - 1.0) / 2.0);
    assert_eq!(apply_look_at_height(3, &places), 2.0);
    assert_eq!(apply_look_at_height(1, &[look_place(0.0, Some(LOOK_AT_HEIGHT))]), 0.0);
}

/// ApplyLookAtHeight 0x007DE060 (JZ 0x007DE0D9, JZ 0x007DE1A6): a place no actor jumped to adds nothing and is not
/// counted, so it does not dilute the average, wherever it stands.
#[test]
fn apply_look_at_height_0x007de060_a_place_no_actor_jumped_to_counts_for_nothing() {
    let h = Some(LOOK_AT_HEIGHT + 1.0);
    assert_eq!(
        apply_look_at_height(1, &[look_place(100.0, None), look_place(2.0, h)]),
        3.0
    );
    assert_eq!(
        apply_look_at_height(1, &[look_place(2.0, h), look_place(100.0, None)]),
        3.0
    );
    assert_eq!(
        apply_look_at_height(3, &[look_place(2.0, h), look_place(-7.0, None), look_place(4.0, h)]),
        3.0
    );
}

/// ApplyLookAtHeight 0x007DE060 (JBE 0x007DE1E5): with no place an actor jumped to the count is 0 and the lift is
/// the untouched sum, 0, whatever the places' ground.
#[test]
fn apply_look_at_height_0x007de060_no_place_counted_lifts_nothing() {
    for kind in [1, 3] {
        assert_eq!(apply_look_at_height(kind, &[]), 0.0);
        assert_eq!(
            apply_look_at_height(kind, &[look_place(5.0, None), look_place(-2.0, None)]),
            0.0
        );
    }
}

/// ApplyLookAtHeight 0x007DE060 takes the jumped actor's GetHeight: one with no record lifts a type 1 camera by its
/// ground delta alone (1.75 less 1.75), one with a record by its height less 1.75 too.
#[test]
fn get_height_0x007ce5e0_an_actor_with_no_record_adds_only_its_ground_delta() {
    let place = |record| LookPlace {
        ground_delta: 0.5,
        actor_height: Some(get_height(record)),
    };
    assert!((apply_look_at_height(1, &[place(None)]) - 0.5).abs() < 1e-6);
    assert!((apply_look_at_height(1, &[place(Some(2.25))]) - 1.0).abs() < 1e-6);
}

/// Its callers through FindActorById 0x007D0470: `CollectDependencies` (0x007D7180) adds the first actor of a
/// shared id and nothing for an id no actor has; `ActionMakeActiveCamera::Update` (0x007D11E0) clears the camera on
/// an id no actor has.
#[test]
fn find_actor_by_id_callers_take_the_first_and_drop_a_missing_id() {
    let ids = [10, 11, 11];
    let deps = actor_dependencies(&ids, &[Some(11), None, None], &[vec![99, 10], vec![], vec![]]);
    assert_eq!(deps[0], vec![1, 0]);
    assert_eq!(make_active_camera(Some(11), &[10, 11, 11], 99), None);
    assert_eq!(make_active_camera(Some(10), &[10, 11, 11], 11), Some(11));
}

/// Places for the ApplyLookAtPitch 0x007DE220 tests: both actors of the default height, no ground deltas, A at the
/// origin and B 10 m along +y.
fn pitch_places() -> PitchPlaces {
    PitchPlaces {
        height_a: LOOK_AT_HEIGHT,
        ground_delta_a: 0.0,
        ground_delta_b: 0.0,
        height_b: LOOK_AT_HEIGHT,
        place_a: Vec3::new(0.0, 0.0, 0.0),
        place_b: Vec3::new(0.0, 10.0, 0.0),
    }
}

/// Whether two quaternions are the same within 1e-5, component by component.
fn quat_near(a: Quat, b: Quat) -> bool {
    a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// ApplyLookAtPitch 0x007DE220 (0x007DE35C..0x007DE439): the camera's z gains d * (heightA / 1.75) - d +
/// groundDeltaA, d being its z less place A's; its turn is multiplied by the pitch atan(vertical / horizontal)
/// about its own X axis.
#[test]
fn apply_look_at_pitch_lifts_the_camera_and_tilts_it_toward_the_place() {
    // A camera 2 m above place A, looking along +y; place B 10 m ahead. Actor A is as tall as the default, so the
    // height lift is only the ground delta; B's actor is 2.75 m, so the vertical part is 1 m less the lift of 0.5.
    let places = PitchPlaces {
        height_a: 1.75,
        ground_delta_a: 0.5,
        ground_delta_b: 0.0,
        height_b: 2.75,
        place_a: Vec3::new(0.0, 0.0, 0.0),
        place_b: Vec3::new(0.0, 10.0, 0.0),
    };
    let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), Quat::IDENTITY, &places);
    assert!((position.z - 2.5).abs() < 1e-5, "{position:?}");
    let expected = (0.5f32 / 10.0).atan();
    let forward = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
    assert!((forward.z.asin() - expected).abs() < 1e-4, "{forward:?}");
    // The height of A scales the camera's height over it: a 3.5 m actor doubles d.
    let tall = PitchPlaces {
        height_a: 3.5,
        ground_delta_a: 0.0,
        ..places
    };
    let (position, _) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), Quat::IDENTITY, &tall);
    assert!((position.z - 4.0).abs() < 1e-5, "{position:?}");
}

/// ApplyLookAtPitch 0x007DE220 writes only the camera's z (+0x58, 0x007DE430): its x and y come back as they went
/// in.
#[test]
fn apply_look_at_pitch_0x007de220_keeps_the_cameras_x_and_y() {
    let places = PitchPlaces {
        height_a: 3.5,
        ground_delta_a: 0.5,
        height_b: 3.0,
        ..pitch_places()
    };
    let (position, _) = apply_look_at_pitch(Vec3::new(1.5, -2.5, 3.0), Quat::from_rotation_z(0.4), &places);
    assert_eq!((position.x, position.y), (1.5, -2.5));
    assert!((position.z - 3.0).abs() > 0.1, "{position:?}");
}

/// 0x007DE31C..0x007DE387 (ApplyLookAtPitch 0x007DE220, 0x007DE35C..0x007DE439): the camera's z gains d * (heightA
/// / 1.75) - d + groundDeltaA, d its z less place A's world z.
#[test]
fn apply_look_at_pitch_0x007de220_lifts_the_camera_by_as_height_over_1_75_and_as_ground_delta() {
    let at = Vec3::new(0.0, 0.0, 3.0);
    // d is 2 (A at z 1): a default-height actor lifts by the ground delta alone.
    let even = PitchPlaces {
        ground_delta_a: 0.25,
        place_a: Vec3::new(0.0, 0.0, 1.0),
        ..pitch_places()
    };
    let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &even);
    assert!((position.z - 3.25).abs() < 1e-6, "{position:?}");
    // An actor twice the height doubles d: 2 * 2 - 2 + 0.25.
    let tall = PitchPlaces {
        height_a: LOOK_AT_HEIGHT * 2.0,
        ..even
    };
    let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &tall);
    assert!((position.z - 5.25).abs() < 1e-6, "{position:?}");
    // Half the height halves it: 2 * 0.5 - 2 + 0.25.
    let short = PitchPlaces {
        height_a: LOOK_AT_HEIGHT / 2.0,
        ..even
    };
    let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &short);
    assert!((position.z - 2.25).abs() < 1e-6, "{position:?}");
}

/// 0x007DE27C, 0x007DE295: the lift is A's actor's height and A's ground delta; B's ground delta and height do not
/// move the camera, and an actor with no record (`GetHeight` 0x007CE5E0's default) scales d by one.
#[test]
fn apply_look_at_pitch_0x007de220_lifts_by_as_ground_delta_not_bs() {
    let at = Vec3::new(0.0, 0.0, 2.0);
    let b_only = PitchPlaces {
        height_a: get_height(None),
        ground_delta_b: 0.75,
        height_b: 4.0,
        ..pitch_places()
    };
    let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &b_only);
    assert!((position.z - 2.0).abs() < 1e-6, "{position:?}");
    let a_only = PitchPlaces {
        ground_delta_a: 0.75,
        ..b_only
    };
    let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &a_only);
    assert!((position.z - 2.75).abs() < 1e-6, "{position:?}");
}

/// 0x007DE3AB..0x007DE3F8: the pitch is atan(vertical / horizontal), vertical heightB - 1.75 + groundDeltaB less
/// the lift; the camera's forward comes to that angle above the horizontal.
#[test]
fn apply_look_at_pitch_0x007de220_pitches_by_the_atan_of_bs_rise_less_the_lift_over_the_distance() {
    // The camera at A, so the lift is A's ground delta, 0.25; B's actor rises 1 over the default and its ground
    // 0.5.
    let places = PitchPlaces {
        ground_delta_a: 0.25,
        ground_delta_b: 0.5,
        height_b: LOOK_AT_HEIGHT + 1.0,
        ..pitch_places()
    };
    let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &places);
    let expected = (1.25f32 / 10.0).atan();
    let forward = turn.y_axis();
    assert!((forward.z.asin() - expected).abs() < 1e-5, "{forward:?}");
    assert!(forward.x.abs() < 1e-6, "{forward:?}");
    // A lift above B's rise pitches down.
    let down = PitchPlaces {
        ground_delta_a: 2.25,
        ..places
    };
    let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &down);
    let expected = (-0.75f32 / 10.0).atan();
    assert!((turn.y_axis().z.asin() - expected).abs() < 1e-5, "{:?}", turn.y_axis());
}

/// 0x007DE356 before 0x007DE430: the horizontal is measured from the camera's position before its lift. With a
/// camera already pitched, its forward has a z, so the lifted position would project differently.
#[test]
fn apply_look_at_pitch_0x007de220_measures_the_horizontal_from_the_unlifted_camera() {
    let a = 0.3f32;
    let orientation = Quat::from_rotation_x(a);
    // d is 2 and A twice the default height: a lift of 2. B rises 3, so the vertical is 1.
    let places = PitchPlaces {
        height_a: LOOK_AT_HEIGHT * 2.0,
        height_b: LOOK_AT_HEIGHT + 3.0,
        ..pitch_places()
    };
    let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), orientation, &places);
    assert!((position.z - 4.0).abs() < 1e-5, "{position:?}");
    // From the old position the vector to B is (0, 10, -2); along the forward (0, cos a, sin a) that is
    // 10 cos a - 2 sin a, whose horizontal part is that times cos a.
    let horizontal = (10.0 * a.cos() - 2.0 * a.sin()) * a.cos();
    let angle = (1.0 / horizontal).atan();
    let expected = Quat::from_axis_angle(orientation.x_axis(), angle) * orientation;
    assert!(quat_near(turn, expected), "{turn:?} {expected:?}");
    // From the lifted position (z 4) it would be 10 cos a - 4 sin a: a different turn.
    let lifted = ((10.0 * a.cos() - 4.0 * a.sin()) * a.cos()).recip().atan();
    let wrong = Quat::from_axis_angle(orientation.x_axis(), lifted) * orientation;
    assert!(!quat_near(turn, wrong), "{turn:?}");
}

/// `Vector3::ProjectOnto` 0x0076EA20 onto `GetYAxis` 0x004CBD30: only the part of the way to B along the camera's
/// forward counts, so B set aside sideways pitches the camera the same.
#[test]
fn apply_look_at_pitch_0x007de220_counts_only_the_way_to_b_along_the_cameras_forward() {
    let ahead = PitchPlaces {
        height_b: LOOK_AT_HEIGHT + 1.0,
        ..pitch_places()
    };
    let aside = PitchPlaces {
        place_b: Vec3::new(5.0, 10.0, 0.0),
        ..ahead
    };
    let at = Vec3::new(0.0, 0.0, 0.0);
    let (_, straight) = apply_look_at_pitch(at, Quat::IDENTITY, &ahead);
    let (_, sideways) = apply_look_at_pitch(at, Quat::IDENTITY, &aside);
    assert!(quat_near(straight, sideways), "{straight:?} {sideways:?}");
    // The pitch is that of 10 m, not of the 11.18 m to B.
    assert!((straight.y_axis().z.asin() - 0.1f32.atan()).abs() < 1e-5);
}

/// 0x007DE405..0x007DE44F: the new turn is `FromAxisAngle` 0x004CBC40 about the camera's own X axis (`GetXAxis`
/// 0x004CBCE0) by the pitch, multiplied on the left of the old turn (`Multiply` 0x004CB640, the pitch first). A
/// camera turned in yaw pitches up about its own right, not the world's +x.
#[test]
fn apply_look_at_pitch_0x007de220_puts_the_pitch_about_the_cameras_own_x_on_the_left() {
    let orientation = Quat::from_rotation_z(0.7);
    let forward = orientation.y_axis();
    let places = PitchPlaces {
        height_b: LOOK_AT_HEIGHT + 1.0,
        place_b: forward * 10.0,
        ..pitch_places()
    };
    let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), orientation, &places);
    let angle = 0.1f32.atan();
    let pitch = Quat::from_axis_angle(orientation.x_axis(), angle);
    assert!(quat_near(turn, pitch * orientation), "{turn:?}");
    assert!(!quat_near(turn, orientation * pitch), "the order matters for these two");
    let tilted = turn.y_axis();
    assert!((tilted.z.asin() - angle).abs() < 1e-5, "{tilted:?}");
    // The heading stays the camera's: its forward's x and y keep their ratio.
    assert!((tilted.x * forward.y - tilted.y * forward.x).abs() < 1e-5, "{tilted:?}");
}

/// A vertical of nothing (B's actor of the default height, no ground deltas, the camera at A's height): a pitch of
/// 0 leaves the turn as it was.
#[test]
fn apply_look_at_pitch_0x007de220_with_nothing_to_rise_keeps_the_turn() {
    let orientation = Quat::from_rotation_z(0.7);
    let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), orientation, &pitch_places());
    assert!(quat_near(turn, orientation), "{turn:?}");
    assert_eq!(position, Vec3::new(0.0, 0.0, 0.0));
}

/// 0x007DE3AB..0x007DE3FD: `heightB - 1.75 + groundDeltaB` is worked wide and rounded to a float once (0x007DE3B9),
/// not after each step; the vertical over the float horizontal is rounded to a float (0x007DE3F0) and its
/// arctangent, worked wide, to a float (0x007DE3FD). A height of 0.1 and a ground delta of 1.65: as floats 0.1 -
/// 1.75 rounds to -1.65 and the sum is 0, no pitch; worked wide it is -3 * 2^-27, and the camera pitches down by
/// that over the 10 m.
#[test]
fn apply_look_at_pitch_0x007de220_rounds_bs_rise_once_and_the_quotient_before_the_arctangent() {
    let (height_b, ground_delta_b) = (0.1f32, 1.65f32);
    assert_eq!(
        (height_b - LOOK_AT_HEIGHT) + ground_delta_b,
        0.0,
        "a float at each step loses it"
    );
    let places = PitchPlaces {
        ground_delta_b,
        height_b,
        ..pitch_places()
    };
    let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &places);
    let rise = -3.0 * 2.0f32.powi(-27);
    let angle = f64::from((f64::from(rise) / 10.0) as f32).atan() as f32;
    let expected = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle);
    assert!(turn.x < 0.0, "{turn:?}");
    assert_eq!((turn.x, turn.w), (expected.x, expected.w), "{turn:?}");
}

/// CutscenePlayer::ApplyHenchmanActions 0x007DF120, the first loop: the henchman's animations from the last down to
/// index 1 are removed (0x007DF193), the action at 0 is never examined (0x007DF1AA, 0x007DF1AC), and an action of
/// another type stays.
#[test]
fn apply_henchman_actions_removes_later_animations_and_keeps_the_first() {
    let other = Act {
        kind: OTHER_KIND,
        target: 0,
        tag: 'b',
    };
    let mut actors = vec![
        vec![
            act(ActionKind::PlayAnimation, 'a'),
            other.clone(),
            act(ActionKind::PlayAnimation, 'c'),
        ],
        vec![act(ActionKind::PlayAnimation, 'd'), act(ActionKind::PlayAnimation, 'e')],
    ];
    let bystander = actors[BYSTANDER].clone();
    apply(&mut actors, HENCHMAN, &[]);
    assert_eq!(actors[HENCHMAN], [act(ActionKind::PlayAnimation, 'a'), other]);
    assert_eq!(actors[BYSTANDER], bystander, "no other actor's animations are touched");
    // Two later animations side by side both go; the first stays whatever follows.
    let mut three = vec![vec![
        act(ActionKind::PlayAnimation, 'a'),
        act(ActionKind::PlayAnimation, 'b'),
        act(ActionKind::PlayAnimation, 'c'),
    ]];
    apply(&mut three, HENCHMAN, &[]);
    assert_eq!(three[HENCHMAN], [act(ActionKind::PlayAnimation, 'a')]);
    let mut alone = vec![vec![act(ActionKind::PlayAnimation, 'a')]];
    apply(&mut alone, HENCHMAN, &[]);
    assert_eq!(
        alone[HENCHMAN],
        [act(ActionKind::PlayAnimation, 'a')],
        "0x007DF155: a list of one is skipped"
    );
}

/// Fixture: a type byte `CreateAction` 0x007DDAA0's switch has no case for.
const UNMADE_KIND: u8 = 5;

/// The strip reads only the henchman's list (+0x22C): another actor's animations, its first or later, all stay;
/// with the henchman second in the list, the first actor's are kept too.
#[test]
fn apply_henchman_actions_0x007df120_strips_animations_only_from_the_henchman() {
    let other = vec![act(ActionKind::PlayAnimation, 'a'), act(ActionKind::PlayAnimation, 'b')];
    let mut actors = vec![
        other.clone(),
        vec![act(ActionKind::SpeakLine, 'c'), act(ActionKind::PlayAnimation, 'd')],
    ];
    apply(&mut actors, BYSTANDER, &[]);
    assert_eq!(actors[HENCHMAN], other);
    assert_eq!(actors[BYSTANDER], [act(ActionKind::SpeakLine, 'c')]);
}

/// `Actor::AddAction` 0x007DEAC0 pushes only what `CreateAction` 0x007DDAA0 made (0x007DEAD6): a template action of
/// a type its switch has no case for is not added, and the ones around it still are, in order.
#[test]
fn apply_henchman_actions_0x007df120_adds_no_template_action_create_action_makes_nothing_of() {
    assert_eq!(ActionKind::from_number(UNMADE_KIND), None);
    let unmade = Act {
        kind: UNMADE_KIND,
        target: 0,
        tag: 'x',
    };
    let mut actors = vec![vec![act(ActionKind::SpeakLine, 'a')]];
    apply(
        &mut actors,
        HENCHMAN,
        &[act(ActionKind::Rotate, 'b'), unmade, act(ActionKind::Sound, 'c')],
    );
    assert_eq!(
        actors[HENCHMAN],
        [
            act(ActionKind::SpeakLine, 'a'),
            act(ActionKind::Rotate, 'b'),
            act(ActionKind::Sound, 'c')
        ]
    );
}

/// 0x007DF2D8: the henchman's walk runs down to index 0, so a head-tracking action aimed at 0xEE6B2800 goes
/// wherever it sits, first, among its own or among the template's; the others keep their order.
#[test]
fn apply_henchman_actions_0x007df120_removes_every_henchman_aimed_look_from_the_henchman() {
    let mut actors = vec![vec![
        look(HENCHMAN_TARGET, 'a'),
        act(ActionKind::SpeakLine, 'b'),
        look(HENCHMAN_TARGET, 'c'),
    ]];
    apply(
        &mut actors,
        HENCHMAN,
        &[look(HENCHMAN_TARGET, 'd'), act(ActionKind::Sound, 'e')],
    );
    assert_eq!(
        actors[HENCHMAN],
        [act(ActionKind::SpeakLine, 'b'), act(ActionKind::Sound, 'e')]
    );
}
