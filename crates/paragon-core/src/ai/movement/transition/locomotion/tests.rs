use super::super::turns_left;
use super::*;

/// `StopTriggerGuard` (0x00A6ACF0) case by case: the clip's end translation and the guard.
#[test]
fn stop_trigger_guard_0x00a6acf0() {
    #[rustfmt::skip]
    let cases = [
        // No node for the clip named (0x00A6AD09) leaves the 0 loaded at 0x00A6ACF1.
        ("no clip", None, 0.0),
        // A quarter ([`STOP_TRAVEL_FLOOR`], 0x00AE7FE8) of the end translation's length.
        ("a quarter of the travel", Some(Vec3::new(0.0, 0.4, 0.0)), 0.1),
        ("no travel", Some(Vec3::ZERO), 0.0),
        // The length counts +0x28 (z) as well as x and y (0x00A6AD11, 0x00A6AD20).
        ("x and z", Some(Vec3::new(3.0, 0.0, 4.0)), 1.25),
        ("z alone", Some(Vec3::new(0.0, 0.0, 2.0)), 0.5),
        ("all three", Some(Vec3::new(2.0, 3.0, 6.0)), 1.75),
        // Squared components: the sign of the travel does not matter, and the guard is never negative.
        ("a travel backward", Some(Vec3::new(-3.0, -4.0, 0.0)), 1.25),
        ("the same travel forward", Some(Vec3::new(3.0, 4.0, 0.0)), 1.25),
    ];
    for (case, end, guard) in cases {
        assert_eq!(stop_trigger_guard(end), guard, "{case}");
    }
    assert_eq!(STOP_TRAVEL_FLOOR * 0.4, 0.1);
    assert_eq!(
        stop_trigger_guard(Some(Vec3::new(-3.0, -4.0, 0.0))),
        stop_trigger_guard(Some(Vec3::new(3.0, 4.0, 0.0))),
        "either sign"
    );
    assert!(stop_trigger_guard(Some(Vec3::new(-0.1, -0.2, -0.3))) > 0.0);
}

/// The clip measured is `GetTransitionClipId`'s (0x00A69BA0) with argument 0 (0x00A6ACF3): the stop clip held in
/// mode 8 (+0x5C), else the one event 25 named (+0x60); the pause is none, so the guard is 0.
#[test]
fn stop_trigger_guard_0x00a6acf0_measures_the_clip_the_chooser_names() {
    assert_eq!(
        get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 101, 102),
        101
    );
    assert_eq!(get_transition_clip_id(true, false, false, 4, 101, 102), 102);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 102), 102);
    let travels = |id: i32| match id {
        101 => Some(Vec3::new(0.0, 0.4, 0.0)),
        102 => Some(Vec3::new(0.0, 2.0, 0.0)),
        _ => None,
    };
    let guard = |mode, playing, named| {
        let id = get_transition_clip_id(true, false, false, mode, playing, named);
        stop_trigger_guard((id != 0).then(|| travels(id)).flatten())
    };
    assert_eq!(guard(ANIM_MODE_STOP, 101, 102), 0.1);
    assert_eq!(guard(4, 101, 102), 0.5);
    assert_eq!(guard(0, 0, PAUSE_CLIP_ID), 0.0);
}

/// `EnterStart` 0x00A6AE30 case by case: (angle, left turn bit, running) and the row and yaw scale it plays.
#[test]
fn enter_start_0x00a6ae30_plays_the_start_of_its_angle() {
    #[rustfmt::skip]
    let cases = [
        // 0x00A6AEBE: under 45 degrees (float 0x00B59A6C) the straight start, 84 at a run speed (`NEG`/`SBB` of
        // `IsRunSpeed`, 0x00A6AEC0..0x00A6AEC6), 85 at a walk, either side, the yaw scale kept at 1.
        ("straight ahead", (0.0, false, true), (84, 1.0)),
        ("straight, left", (0.0, true, true), (84, 1.0)),
        ("30 degrees", (30.0, false, true), (84, 1.0)),
        ("30 degrees, left", (30.0, true, true), (84, 1.0)),
        ("just under 45, walking", (44.99, false, false), (85, 1.0)),
        ("just under 45, left, walking", (44.99, true, false), (85, 1.0)),
        ("44.9 degrees, left", (44.9, true, true), (84, 1.0)),
        ("10 degrees, walking", (10.0, false, false), (85, 1.0)),
        // 0x00A6AECD..0x00A6AF04: from 45 to under 157.5 (float 0x00B59A70) the 90-degree starts, 0x5B + left + 2
        // for a walk, the yaw scale angle / 90 (0x00A6AEDE).
        ("45 degrees", (45.0, false, true), (91, 0.5)),
        ("45 degrees, left", (45.0, true, true), (92, 0.5)),
        ("45 degrees, walking", (45.0, false, false), (93, 0.5)),
        ("45 degrees, left, walking", (45.0, true, false), (94, 0.5)),
        ("90 degrees, left", (90.0, true, true), (92, 1.0)),
        ("90 degrees, walking", (90.0, false, false), (93, 1.0)),
        ("90 degrees, left, walking", (90.0, true, false), (94, 1.0)),
        ("135 degrees", (135.0, false, true), (91, 1.5)),
        ("157.4 degrees", (157.4, false, true), (91, 157.4 / 90.0)),
        ("157.4 degrees, walking", (157.4, false, false), (93, 157.4 / 90.0)),
        // 0x00A6AF06..0x00A6AF2E: at 157.5 and over the 180-degree starts, 0x57 + left + 2 for a walk, the yaw
        // scale angle / 180 (0x00A6AF08).
        ("157.5 degrees", (157.5, false, true), (87, 157.5 / 180.0)),
        ("180 degrees, left", (180.0, true, true), (88, 1.0)),
        ("180 degrees, walking", (180.0, false, false), (89, 1.0)),
        ("180 degrees, left, walking", (180.0, true, false), (90, 1.0)),
        ("170 degrees, left, walking", (170.0, true, false), (90, 170.0 / 180.0)),
    ];
    for (case, (angle, left, running), (row, yaw)) in cases {
        let (got_row, got_yaw) = start_row(angle, left, running);
        assert_eq!(got_row, row, "{case}");
        assert!((got_yaw - yaw).abs() < 1e-6, "{case}: {got_yaw}");
    }
}

/// 0x00A6AEBE (`TEST AH, 5` / `JP`) and 0x00A6AEDA (`TEST AH, 0x41` / `JNZ`): a NaN angle is neither under 45 nor
/// under 157.5, so it takes the 180-degree start, its yaw scale NaN.
#[test]
fn enter_start_0x00a6ae30_nan_angle_takes_the_180_degree_start() {
    let (row, yaw) = start_row(f32::NAN, false, true);
    assert_eq!(row, 87);
    assert!(yaw.is_nan());
    assert_eq!(start_row(f32::NAN, true, false).0, 90);
}

/// The side is the turn bit 4 (`ComputeMoveFlags` 0x00A6A0B0: z of facing x desired facing above 0), read at
/// 0x00A6AE99; a right turn or no turn (z 0, the move straight ahead or straight behind) adds nothing.
#[test]
fn enter_start_0x00a6ae30_side_is_the_left_turn_bit() {
    let facing = Vec3::new(0.0, 1.0, 0.0);
    assert!(turns_left(facing, Vec3::new(-1.0, 0.0, 0.0)));
    assert!(!turns_left(facing, Vec3::new(1.0, 0.0, 0.0)));
    assert!(!turns_left(facing, Vec3::new(0.0, -1.0, 0.0)));
    assert!(!turns_left(facing, facing));
    assert_eq!(
        start_row(90.0, turns_left(facing, Vec3::new(-1.0, 0.0, 0.0)), true).0,
        92
    );
    assert_eq!(
        start_row(180.0, turns_left(facing, Vec3::new(0.0, -1.0, 0.0)), true).0,
        87
    );
}

/// 0x00A6AE90..0x00A6AEA4: run or walk is `IsRunSpeed` (0x00A69C70) of the input's target speed (+0x138), so a
/// walk's pace a follower's catch-up lifts to the run speed takes the run's start, and one under the run speed less
/// [`crate::math::TOLERANCE`] the walk's.
#[test]
fn enter_start_0x00a6ae30_runs_by_the_target_speed() {
    let (walk, run, catch_up) = (2.0, 4.5, 3.0);
    let start = |target: f32| start_row(0.0, false, crate::ai::movement::is_run_speed(target, run)).0;
    assert_eq!(start(walk), 85);
    assert_eq!(start(walk + catch_up), 84);
    assert_eq!(start(run), 84);
    assert_eq!(start(4.4), 85);
    assert_eq!(start(f32::NAN), 85);
}

/// 0x00A6AF70..0x00A6AF9A: the travel shortened to the distance left only where 0 < remaining < travel; nothing or
/// less left, a NaN distance, or the travel or more left keeps 1 (0x00A6AE3D).
#[test]
fn enter_start_0x00a6ae30_shortens_the_travel_to_the_distance_left() {
    assert_eq!(start_translation_scale(1.0, 2.0), 0.5);
    assert_eq!(start_translation_scale(0.5, 2.0), 0.25);
    assert_eq!(start_translation_scale(0.0, 2.0), 1.0);
    assert_eq!(start_translation_scale(-1.0, 2.0), 1.0);
    assert_eq!(start_translation_scale(f32::NAN, 2.0), 1.0);
    assert_eq!(start_translation_scale(2.0, 2.0), 1.0);
    assert_eq!(start_translation_scale(3.0, 2.0), 1.0);
    // A start clip's own travel: shortened, never lengthened.
    assert_eq!(start_translation_scale(0.186, 0.372), 0.5);
    assert_eq!(start_translation_scale(5.0, 0.372), 1.0);
    assert_eq!(start_translation_scale(0.0, 0.372), 1.0);
}

/// `EnterStop` 0x00A6AD50 case by case: (distance left, the clip's travel) and the translation scale.
#[test]
fn enter_stop_0x00a6ad50_scales_the_travel_to_the_distance_left() {
    #[rustfmt::skip]
    let cases = [
        // 0x00A6AD90: exactly nothing left is scaled too, to the floor.
        ("nothing left", (0.0, FIXTURE_TRAVEL), STOP_TRAVEL_FLOOR),
        // 0x00A6ADD3: with distance left the scale is that distance over the clip's travel, with no upper bound.
        ("short of the travel", (1.5, 2.0), 0.75),
        ("the travel", (2.0, 2.0), 1.0),
        ("past the travel", (10.0, 2.0), 5.0),
        ("far past it", (1000.0, 0.5), 2000.0),
        // 0x00A6ADD7..0x00A6ADEC: a ratio under the floor (double 0x00AE7FE8) is raised to it; one at it or over it
        // is kept.
        ("a ratio under the floor", (0.1, 2.0), STOP_TRAVEL_FLOOR),
        ("a ratio at the floor", (0.5, 2.0), STOP_TRAVEL_FLOOR),
        ("a ratio over the floor", (0.6, 2.0), 0.3),
        // 0x00A6AD83..0x00A6AD90: with less than 0 left (the -1 of a stop asked from outside) or a NaN distance,
        // the scale stays 1 (0x00A6AD7D): the jump at 0x00A6AD90 goes past the clip's lookup and the division to
        // `PlayTransition` (0x00A6ADF0).
        ("behind", (FIXTURE_BEHIND, FIXTURE_TRAVEL), 1.0),
        ("a stop asked from outside", (-1.0, 2.0), 1.0),
        ("just behind", (-0.0001, 2.0), 1.0),
        ("a NaN distance", (f32::NAN, 2.0), 1.0),
        ("behind, no travel", (-1.0, 0.0), 1.0),
    ];
    for (case, (remaining, travel), scale) in cases {
        assert_eq!(stop_translation_scale(remaining, travel), scale, "{case}");
    }
    // A stop clip's own travel: made the distance left, at least a quarter, no upper bound.
    assert!((stop_translation_scale(0.0479, 0.0958) - 0.5).abs() < 1e-6);
    assert_eq!(stop_translation_scale(0.01, 0.0958), 0.25);
    assert!((stop_translation_scale(0.1916, 0.0958) - 2.0).abs() < 1e-5);
    assert_eq!(STOP_TRAVEL_FLOOR, 0.25);
    // A NaN ratio (the unordered compare jumps to keep it) is kept.
    assert!(stop_translation_scale(f32::INFINITY, f32::INFINITY).is_nan());
}

/// The chooser (`GetTransitionClipId` 0x00A69BA0 with argument 1): the pause and no clip are none.
#[test]
fn stop_row_answers_the_pause_as_none() {
    assert_eq!(stop_row(1), None);
    assert_eq!(stop_row(0), None);
    assert_eq!(stop_row(74), Some(74));
}

/// `UpdateMotion` 0x00A6BD80: the start is begun again only under 250 ms played (`JGE` at 0x00A6BDC7: 250 itself is
/// past it), only from a target that is not a run's (0x00A6BDDC) to one that is (0x00A6BDEF).
#[test]
fn update_motion_0x00a6bd80_restarts_a_start_turned_to_a_run_in_its_first_quarter_second() {
    assert!(restarts_start(0, FIXTURE_WALK, FIXTURE_RUN, FIXTURE_RUN));
    assert!(restarts_start(
        START_RESTART_MS - 1,
        FIXTURE_WALK,
        FIXTURE_RUN,
        FIXTURE_RUN
    ));
    assert!(!restarts_start(
        START_RESTART_MS,
        FIXTURE_WALK,
        FIXTURE_RUN,
        FIXTURE_RUN
    ));
    assert!(
        !restarts_start(0, FIXTURE_RUN, FIXTURE_RUN, FIXTURE_RUN),
        "a run all along"
    );
    assert!(
        !restarts_start(0, FIXTURE_WALK, FIXTURE_WALK, FIXTURE_RUN),
        "a walk all along"
    );
    assert!(
        !restarts_start(0, FIXTURE_RUN, FIXTURE_WALK, FIXTURE_RUN),
        "a run turned to a walk"
    );
    // From standing (the target 0 of `SetState` 0 or 3) to a run is a restart too, where the mode is 4.
    assert!(restarts_start(0, 0.0, FIXTURE_RUN, FIXTURE_RUN));
}

/// 0x00A6BD88..0x00A6BD98: only the backward bit (2) is compared; the forward, turn, strafe and height bits are
/// not.
#[test]
fn update_motion_0x00a6bd80_forgets_the_stop_row_on_the_backward_bit_alone() {
    let none = crate::ai::movement::MoveFlags::NONE;
    let mut backward = none;
    backward.backward = true;
    assert!(forgets_stop_row(&backward, &none));
    assert!(forgets_stop_row(&none, &backward));
    assert!(!forgets_stop_row(&backward, &backward));
    let mut others = [none; 6];
    others[0].forward = true;
    others[1].turn_left = true;
    others[2].turn_right = true;
    others[3].strafe_left = true;
    others[4].strafe_right = true;
    others[5].height_changed = true;
    for other in others {
        assert!(!forgets_stop_row(&other, &none), "{other:?}");
    }
}

/// Fixture: a walking speed (an appearance's Game_WalkSpeed), metres a second.
const FIXTURE_WALK: f32 = 1.5;

/// Fixture: a running speed (Game_RunSpeed).
const FIXTURE_RUN: f32 = 4.5;

/// Fixture: a run stop's travel, metres.
const FIXTURE_TRAVEL: f32 = 0.0958;

/// Fixture: a distance left before the stop that is behind the creature, metres.
const FIXTURE_BEHIND: f32 = -0.1;

/// `GetTransitionClipId` (0x00A69BA8, 0x00A69BAD): start/stop clips switched off, or the controller strafing, name
/// no clip, whatever the argument, the mode or the ids.
#[test]
fn get_transition_clip_id_0x00a69ba0_names_none_switched_off_or_strafing() {
    for entering in [false, true] {
        assert_eq!(get_transition_clip_id(false, false, entering, ANIM_MODE_STOP, 7, 4), 0);
        assert_eq!(get_transition_clip_id(true, true, entering, ANIM_MODE_STOP, 7, 4), 0);
        assert_eq!(get_transition_clip_id(false, true, entering, 2, 0, 4), 0);
    }
}

/// `GetTransitionClipId` (0x00A69BB3 to 0x00A69BC2): `EnterStop`'s argument 1 takes the id anim event 0x19 named
/// (+0x60), even in mode 8 with a stop clip playing.
#[test]
fn get_transition_clip_id_0x00a69ba0_entering_takes_the_named_id() {
    assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, 4), 4);
    assert_eq!(get_transition_clip_id(true, false, true, 2, 7, 4), 4);
    assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 0, 4), 4);
}

/// `GetTransitionClipId` (0x00A69BB5-0x00A69BC0): with the argument 0, mode 8 and a clip playing (+0x5C) name that
/// clip, even with no id named; another mode, or nothing playing, names the id named.
#[test]
fn get_transition_clip_id_0x00a69ba0_travel_queries_take_the_playing_stop_clip() {
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 4), 7);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 0), 7);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP + 1, 7, 4), 4);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 4), 4);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 0), 0);
}

/// `GetTransitionClipId` (0x00A69BC5-0x00A69BCA): the pause's id is none, whether it was playing or named; only 1
/// is.
#[test]
fn get_transition_clip_id_0x00a69ba0_answers_the_pause_as_none() {
    assert_eq!(
        get_transition_clip_id(true, false, false, ANIM_MODE_STOP, PAUSE_CLIP_ID, 4),
        0
    );
    assert_eq!(
        get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, PAUSE_CLIP_ID),
        0
    );
    assert_eq!(get_transition_clip_id(true, false, false, 2, 7, PAUSE_CLIP_ID), 0);
    assert_eq!(
        get_transition_clip_id(true, false, true, 2, 0, PAUSE_CLIP_ID + 1),
        PAUSE_CLIP_ID + 1
    );
}
