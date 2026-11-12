//! Contracts of the cutscene player, through core's public API (the exe's address in each name).

use paragon_core::cutscene::{Clock, actor_dependencies, bind_order, speak_line_starts, step_order};

/// Fixture: a frame's seconds fed to the clock.
const FRAME: f32 = 0.5;
/// Fixture: no seconds.
const NONE: f32 = 0.0;
/// Fixture: the frames a second of the seek test's cut.
const SEEK_FPS: f32 = 30.0;
/// Fixture: the run time of the seek test's cut.
const SEEK_RUN_TIME: f32 = 10.0;
/// Fixture: the seek test's first skip marker.
const FIRST_MARKER: f32 = 2.0;
/// Fixture: the seek test's second skip marker.
const SECOND_MARKER: f32 = 5.0;
/// Fixture: the seek test's markers.
const MARKERS: [f32; 2] = [FIRST_MARKER, SECOND_MARKER];
/// Fixture: a short update's seconds.
const SHORT: f32 = 0.1;

/// CutscenePlayer::Update 0x007E3D30, state 3 (0x007E42A8 not taken): the warm-up count's switch (0x007E42C4, 0x007E42CD,
/// 0x007E42D2): the first update steps by none (0x007E43CC), the second by none too (0x007E42D9), then the seconds add up
/// (0x007E42EB) and the time shown is the nearest frame (0x007E438C). The clock ends at the last frame, the frames a second
/// times the run time truncated (`CutscenePlayer::Load` 0x007E1B27), clamped there once (0x007E43A6); once ended no clamp is
/// made (0x007E439F), so a cut held at its end (+0x110, 0x007E4418: no Skip once ended, 0x007E440F) runs on past its last
/// frame.
#[test]
fn cutscene_player_update_runs_the_clock_past_the_end_once_ended() {
    let mut clock = Clock::new(30.0, 1.0);
    assert_eq!(clock.update(FRAME).dt, NONE, "the first update steps by none");
    assert_eq!(clock.update(FRAME).dt, NONE, "and the second");
    assert_eq!(clock.t, 0.0);
    let step = clock.update(FRAME).dt;
    assert!((clock.t - 0.5).abs() < 1e-6 && (step - 0.5).abs() < 1e-6);
    assert!(!clock.ended);
    clock.update(0.7);
    assert!(clock.ended, "at the last frame");
    assert!((clock.t - 1.0).abs() < 1e-6, "clamped to it the first time");
    clock.update(0.5);
    assert!(clock.t > 1.5, "once ended the time shown goes on past the last frame");
}

/// CutscenePlayer::Update 0x007E3D30, state 3: a seek target (+0x1B0, set by `SeekToNextSkipMarker` 0x007CF2E0 to the first marker
/// the seconds have not reached, 0x007CF31A) above the seconds once the frame's are added (0x007E4306 not taken) becomes them,
/// the actors are reset and `Step` runs with `playAll` false; the target is cleared (0x007E4377), so the next update plays on.
/// The first update never seeks (0x007E43CC), and a seek with no marker left answers false.
#[test]
fn cutscene_player_update_seeks_to_the_next_skip_marker() {
    let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
    assert!(clock.seek_to_next_skip_marker(&MARKERS));
    let first = clock.update(SHORT);
    assert!(
        !first.reset && !first.play_all,
        "the first update steps by none, playAll false"
    );
    let seek = clock.update(SHORT);
    assert!(
        seek.reset && !seek.play_all,
        "the second update goes to the marker, resetting"
    );
    assert!((clock.t - FIRST_MARKER).abs() < f32::EPSILON && (seek.dt - FIRST_MARKER).abs() < f32::EPSILON);
    let after = clock.update(FRAME);
    assert!(!after.reset && after.play_all, "the target is cleared");
    assert!(
        clock.seek_to_next_skip_marker(&MARKERS),
        "the marker past the seconds is the second"
    );
    clock.update(SHORT);
    assert!((clock.t - SECOND_MARKER).abs() < f32::EPSILON);
    assert!(!clock.seek_to_next_skip_marker(&MARKERS), "none left past the second");
}

/// CutscenePlayer::Load 0x007E1910 (0x007E1B27: `_ftol2_sse` of fps * run time): the last frame is truncated, not rounded, so a
/// run time of 0.99 s at 30 frames a second ends at frame 29.
#[test]
fn cutscene_player_update_ends_at_the_truncated_last_frame() {
    let mut clock = Clock::new(30.0, 0.99);
    clock.update(0.0);
    clock.update(0.0);
    clock.update(0.97);
    assert!(clock.ended, "frame 29 (0.9667 s) is the last");
    assert!((clock.t - 29.0 / 30.0).abs() < 1e-6);
}

/// CutscenePlayer::Update 0x007E3D30: state 0 moves the `HENCHMAN ` actors to the end, in the order of their number
/// (`MoveHenchmanActorsToEnd`, 0x007E3DD8), then the crust actors (`MoveCrustActorsToEnd`, 0x007E3DDF); state 1 binds in that
/// order and then sorts the list (`SortActors`, 0x007E3F45): each actor after the actors it waits on (the one its camera aims at,
/// its LinkToActor targets), the master first. Every step advances them in the sorted order, so the later actor's camera,
/// subtitle and fog stand, and a linked actor follows its target's place of the same step.
#[test]
fn cutscene_player_update_orders_the_actors_before_any_step() {
    let tags: Vec<String> = ["a", "HENCHMAN 2", "HENCHMAN 1", "c", "m"]
        .iter()
        .map(|t| t.to_string())
        .collect();
    let bind = bind_order(&tags, &[false, false, false, true, false]);
    assert_eq!(
        bind,
        [0, 4, 2, 1, 3],
        "henchmen by number to the end, then the crust actor"
    );
    // Actor 0 is linked to actor 3 (id 13); actor 1's camera aims at actor 2 (id 12); actor 4 is the master.
    let ids = [10, 11, 12, 13, 14];
    let deps = actor_dependencies(
        &ids,
        &[None, Some(12), None, None, None],
        &[vec![13], vec![], vec![], vec![], vec![99]],
    );
    assert_eq!(
        deps,
        [vec![3], vec![2], vec![], vec![], vec![]],
        "an id no actor has adds nothing"
    );
    let step = step_order(&bind, &deps, &[false, false, false, false, true]);
    let at = |a: usize| step.iter().position(|&s| s == a).unwrap();
    assert_eq!(step[0], 4, "the master first");
    assert!(at(3) < at(0), "a linked actor after its target");
    assert!(at(2) < at(1), "a camera after the actor it aims at");
    assert_eq!(step.len(), 5);
}

/// ActionSpeakLine::Update 0x007CF840 (0x007CF877..0x007CF8B1): the voice starts only at a run within 0.001 s of the action's
/// start that follows one at or before it, and not while the cut seeks.
#[test]
fn action_speak_line_update_starts_the_voice_only_at_its_first_moment() {
    assert!(speak_line_starts(0.0, 0.033, false), "the run at the action's start");
    assert!(speak_line_starts(0.0005, 0.033, false), "within 0.001 s of it");
    assert!(!speak_line_starts(0.001, 0.033, false), "0.001 s in is too late");
    assert!(
        !speak_line_starts(0.2, 0.033, false),
        "a line first run later never sounds"
    );
    assert!(
        !speak_line_starts(0.0005, 0.0001, false),
        "the run before was already inside the action"
    );
    assert!(!speak_line_starts(0.0, 0.033, true), "while seeking it does not sound");
}

/// Actor::Advance 0x007DA1E0 calls UpdateBetweenCategories (0x007D8610) before each action with the category of the action before it
/// (-1 for the first, 0x007DA2FF) and once after the last with 0x7FFFFFFF (0x007DA314): the gads' crossing is made going from 20
/// or below to above 20 (0x007D8625), the offset's from 49 or below to above 49 (0x007D8744).
#[test]
fn actor_advance_crosses_the_gads_at_20_and_the_offset_at_50() {
    use paragon_core::cutscene::{AFTER_LAST, BEFORE_FIRST, crossings};
    assert_eq!(crossings(BEFORE_FIRST, 20), (false, false));
    assert_eq!(crossings(20, 21), (true, false));
    assert_eq!(crossings(BEFORE_FIRST, 30), (true, false));
    assert_eq!(crossings(49, 50), (false, true));
    assert_eq!(crossings(10, 60), (true, true));
    assert_eq!(crossings(60, 70), (false, false));
    assert_eq!(crossings(20, AFTER_LAST), (true, true));
    assert_eq!(crossings(50, AFTER_LAST), (false, false), "past both already");
    // A list that runs back down crosses again (0x007DA354: every entry, live or not).
    assert_eq!(crossings(60, 10), (false, false));
    assert_eq!(crossings(10, 30), (true, false));
}

/// Actor::Advance 0x007DA40F: with the step's flag clear (a seek) the actions whose slot 0x18 answers true (0x00B232E0, 0x00B23608,
/// 0x00B231F0, 0x00B232B8: AnimateFace, PlayMovie, Sound, SpeakLine) are not updated; the base's answers false.
#[test]
fn actor_advance_skips_the_four_kinds_that_skip_when_seeking() {
    use paragon_core::cutscene::{ActionKind, skips_when_seeking};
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

/// UpdateBetweenCategories 0x007D8740..0x007D87F0: an actor with a camera target is turned to face it in the stage's frame, yaw
/// and pitch from the direction, its roll kept.
#[test]
fn update_between_categories_turns_an_actor_toward_its_camera_target() {
    use paragon_core::animation::quat::Quat;
    use paragon_core::cutscene::camera_target_turn;
    // Along +y: no yaw, no pitch.
    let turn = camera_target_turn([0.0; 3], [0.0, 5.0, 0.0], Quat::IDENTITY);
    assert!(turn.rotate([0.0, 1.0, 0.0])[1] > 0.9999);
    // To -x the yaw is 90 degrees (the game's yaw 0 is +y, increasing toward -x).
    let turn = camera_target_turn([1.0, 1.0, 1.0], [-4.0, 1.0, 1.0], Quat::IDENTITY);
    let forward = turn.rotate([0.0, 1.0, 0.0]);
    assert!(forward[0] < -0.9999, "{forward:?}");
    // Up and away: the elevation of the direction, the roll of the old turn kept.
    let rolled = Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0);
    let turn = camera_target_turn([0.0; 3], [0.0, 1.0, 1.0], rolled);
    assert!((turn.pitch() - 45.0).abs() < 1e-3, "{}", turn.pitch());
    assert!((turn.roll() - 30.0).abs() < 1e-3, "{}", turn.roll());
}

/// ApplyLookAtHeight 0x007DE060 (0x007DE0A3..0x007DE1B4): over the places an actor jumped to, each ground delta, and for type 1 the
/// actor's height less 1.75, divided by their count; a place no actor jumped to counts for nothing; none at all adds 0.
#[test]
fn apply_look_at_height_averages_the_places_actors_jumped_to() {
    use paragon_core::cutscene::{LookPlace, apply_look_at_height};
    let places = [
        LookPlace {
            ground_delta: 0.5,
            actor_height: Some(2.25),
        },
        LookPlace {
            ground_delta: 100.0,
            actor_height: None,
        },
        LookPlace {
            ground_delta: -0.5,
            actor_height: Some(1.75),
        },
    ];
    assert!((apply_look_at_height(3, &places) - 0.0).abs() < 1e-6);
    assert!((apply_look_at_height(1, &places) - 0.25).abs() < 1e-6);
    assert_eq!(apply_look_at_height(1, &[]), 0.0);
}

/// FindActorJumpedToPlaceAt 0x007D0360: of the actors with a JumpToPlace (25) action of the tag begun by the time, the one whose
/// action stops the latest; there is no test against the action's own stop.
#[test]
fn find_actor_jumped_to_place_at_takes_the_latest_stop_among_those_begun() {
    use paragon_core::cutscene::find_actor_jumped_to_place_at;
    let jumps = vec![
        vec![("a", 0.0, 3.0)],
        vec![("a", 1.0, 9.0), ("b", 0.0, 99.0)],
        vec![("a", 5.0, 50.0)],
    ];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(1));
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 6.0), Some(2));
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", -1.0), None);
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "c", 6.0), None);
}

/// ApplyLookAtPitch 0x007DE220 (0x007DE35C..0x007DE439): the camera's z gains d * (heightA / 1.75) - d + groundDeltaA, d being its
/// z less place A's; its turn is multiplied by the pitch atan(vertical / horizontal) about its own X axis.
#[test]
fn apply_look_at_pitch_lifts_the_camera_and_tilts_it_toward_the_place() {
    use paragon_core::animation::quat::Quat;
    use paragon_core::cutscene::{PitchPlaces, apply_look_at_pitch};
    // A camera 2 m above place A, looking along +y; place B 10 m ahead. Actor A is as tall as the default, so the height
    // lift is only the ground delta; B's actor is 2.75 m, so the vertical part is 1 m less the lift of 0.5.
    let places = PitchPlaces {
        height_a: 1.75,
        ground_delta_a: 0.5,
        ground_delta_b: 0.0,
        height_b: 2.75,
        place_a: [0.0, 0.0, 0.0],
        place_b: [0.0, 10.0, 0.0],
    };
    let (position, turn) = apply_look_at_pitch([0.0, 0.0, 2.0], Quat::IDENTITY, &places);
    assert!((position[2] - 2.5).abs() < 1e-5, "{position:?}");
    let expected = (0.5f32 / 10.0).atan();
    let forward = turn.rotate([0.0, 1.0, 0.0]);
    assert!((forward[2].asin() - expected).abs() < 1e-4, "{forward:?}");
    // The height of A scales the camera's height over it: a 3.5 m actor doubles d.
    let tall = PitchPlaces {
        height_a: 3.5,
        ground_delta_a: 0.0,
        ..places
    };
    let (position, _) = apply_look_at_pitch([0.0, 0.0, 2.0], Quat::IDENTITY, &tall);
    assert!((position[2] - 4.0).abs() < 1e-5, "{position:?}");
}
