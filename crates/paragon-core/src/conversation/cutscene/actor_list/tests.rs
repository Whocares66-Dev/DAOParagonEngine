use super::*;
use crate::conversation::cutscene::actor::follower_pose_end;
use crate::conversation::cutscene::clock::Clock;
use crate::conversation::cutscene::tests_support::Act;
use crate::conversation::cutscene::tests_support::BYSTANDER;
use crate::conversation::cutscene::tests_support::HENCHMAN;
use crate::conversation::cutscene::tests_support::HENCHMAN_ID;
use crate::conversation::cutscene::tests_support::OTHER_KIND;
use crate::conversation::cutscene::tests_support::PREV;
use crate::conversation::cutscene::tests_support::TIME;
use crate::conversation::cutscene::tests_support::act;
use crate::conversation::cutscene::tests_support::apply;
use crate::conversation::cutscene::tests_support::look;
use crate::conversation::cutscene::tests_support::near;
use crate::conversation::keep_out::KeepOut;
use crate::math::Quat;
use crate::math::Vec2;

/// The step's times over one action's (start, stop), with nothing else.
fn times_of(start: f32, stop: f32) -> Vec<f32> {
    step_times([(start, stop)], [], PREV, TIME)
}

/// Actor::CollectStepTimes (0x007D8B00) includes both endpoints and records each time once.
#[test]
fn collect_step_times_includes_starts_and_stops_in_the_closed_window() {
    let cases: &[(f32, &[f32])] = &[
        (0.5, &[TIME]),
        (PREV, &[PREV, TIME]),
        (1.5, &[1.5, TIME]),
        (TIME, &[TIME]),
        (3.0, &[TIME]),
    ];
    for &(edge, expected) in cases {
        assert_eq!(times_of(edge, 9.0), expected, "start {edge}");
        assert_eq!(times_of(-5.0, edge), expected, "stop {edge}");
    }
}

/// 0x007D8B5F, 0x007D8C4B: an unordered compare sets C0, C2 and C3, so a start or stop that is not a number is
/// skipped.
#[test]
fn collect_step_times_0x007d8b00_takes_no_time_that_is_not_a_number() {
    assert_eq!(times_of(f32::NAN, f32::NAN), [TIME]);
    assert_eq!(step_times([], [f32::NAN], PREV, TIME), [TIME]);
}

/// `VectorContains` (0x007D3830) before every push: a time already there, from another action, the same action or a
/// pose end, is not added again.
#[test]
fn collect_step_times_0x007d8b00_adds_each_time_once() {
    assert_eq!(
        step_times([(1.5, 1.5), (1.5, 1.8), (1.2, 1.8)], [1.2, 1.8], PREV, TIME),
        [1.2, 1.5, 1.8, TIME]
    );
}

/// 0x007DA138..0x007DA154: each actor's window starts at the time less `Step`'s seconds, so a step by none (the
/// clock's warm-up, the cut's first) has its time alone: an action that starts and stops before 0 adds nothing to
/// it.
#[test]
fn collect_step_times_0x007da0f0_the_window_starts_at_the_time_less_the_steps_seconds() {
    let mut clock = Clock::new(30.0, 10.0);
    let first = clock.update(0.5);
    let start = clock.time() - first.dt;
    assert_eq!(start, 0.0, "the warm-up steps by none");
    assert_eq!(step_times([(-1.0, -0.5)], [], start, clock.time()), [0.0]);
    clock.update(0.5);
    let later = clock.update(0.5);
    assert_eq!(
        clock.time() - later.dt,
        0.0,
        "a later step starts where the last one ended"
    );
    assert_eq!(
        step_times([(0.0, 0.2)], [], 0.0, clock.time()),
        [0.0, 0.2, clock.time()]
    );
}

/// 0x007DA100..0x007DA15F: every actor adds to one list, in the player's order; a time two actors share is listed
/// once.
#[test]
fn collect_step_times_0x007da0f0_pools_every_actors_times_once() {
    let first_actor = [(1.2, 1.6)];
    let second_actor = [(1.6, 1.4)];
    let times = step_times(first_actor.into_iter().chain(second_actor), [], PREV, TIME);
    assert_eq!(times, [1.2, 1.4, 1.6, TIME]);
}

/// 0x007DA18B: the gathered times are sorted ascending before the step's own time is considered.
#[test]
fn collect_step_times_0x007da0f0_sorts_the_times_ascending() {
    let times = step_times([(1.8, 1.3), (1.9, 1.1)], [1.5], PREV, TIME);
    assert_eq!(times, [1.1, 1.3, 1.5, 1.8, 1.9, TIME]);
}

/// 0x007DA195..0x007DA1A5: with no time from any actor the step's only time is its own.
#[test]
fn collect_step_times_0x007da0f0_with_no_times_steps_to_its_time_alone() {
    assert_eq!(step_times([], [], PREV, TIME), [TIME]);
    assert_eq!(times_of(5.0, 6.0), [TIME]);
}

/// 0x007DA1B5..0x007DA1CE: the time is added only where the last time plus 1e-4 is below it; within 1e-4 it is not.
#[test]
fn collect_step_times_0x007da0f0_adds_its_time_only_past_1e4_above_the_last() {
    assert_eq!(times_of(1.5, 1.5), [1.5, TIME]);
    assert_eq!(times_of(1.99995, 1.99995), [1.99995], "within 1e-4 of the time");
    assert_eq!(times_of(TIME, TIME), [TIME], "the time itself, once");
}

/// 0x007DA1B7..0x007DA1C2: the 1e-4 is the double at 0x00B10B98 and the sum is not rounded to a float. 0.9999 plus
/// 1e-4 is below 1 in double, so 1 is added, where the float sum rounds up to 1 and would leave it out.
#[test]
fn collect_step_times_0x007da0f0_tests_the_margin_in_double() {
    let last = 0.9999_f32;
    assert!(f64::from(last) + SEEK_NEAR < 1.0);
    assert!(last + 0.0001_f32 >= 1.0, "the float sum would leave the time out");
    assert_eq!(step_times([(last, last)], [], 0.5, 1.0), [last, 1.0]);
}

/// 0x007D8CED..0x007D8D48: an actor with a pose and a length above 0 adds its pose's end, its start plus its
/// length, in the same window as the actions' times, both ends included.
#[test]
fn collect_step_times_0x007d8b00_adds_the_pose_end_from_prev_to_time() {
    assert_eq!(follower_pose_end(true, 0.5, 1.0), Some(1.5));
    let with_end = |start: f32, length: f32| step_times([], follower_pose_end(true, length, start), PREV, TIME);
    assert_eq!(with_end(1.0, 0.5), [1.5, TIME]);
    assert_eq!(with_end(0.5, 0.5), [PREV, TIME], "an end at prev");
    assert_eq!(with_end(1.5, 0.5), [TIME], "an end at time, once");
}

/// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with no stage file it answers false (0x007D2CE8) and writes
/// nothing, and a stage file with no place or camera gets false from `Stage::GetBounds`, which it passes on
/// (0x007D2CE5): the box `ShowLine` keeps walkers out of stands as it was.
#[test]
fn get_stage_bounds_without_a_stage_or_its_places_leaves_the_box() {
    let mut keep = KeepOut::default();
    keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
    let before = (keep.min, keep.max);
    keep.from_stage(None);
    assert_eq!((keep.min, keep.max), before);
    keep.from_stage(stage_bounds(&[], Vec3::new(10.0, 20.0, 0.0), Quat::IDENTITY));
    assert_eq!((keep.min, keep.max), before);
}

/// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with a stage file it answers `Stage::GetBounds` with the stage's
/// position (+0xA0) as the move and its orientation (+0xB0) as the turn (0x007D2CD3..0x007D2CE0), and that becomes
/// the box.
#[test]
fn get_stage_bounds_sets_the_box_from_the_stage_turned_then_moved() {
    let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
    let bounds = stage_bounds(&[Vec3::new(2.0, 0.0, 0.0)], Vec3::new(10.0, 20.0, 0.0), quarter);
    let mut keep = KeepOut::default();
    keep.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
    keep.from_stage(bounds);
    // (2, 0) turned a quarter is (0, 2); moved to (10, 22); widened by one.
    assert!((keep.min - Vec2::new(9.0, 21.0)).length() < 1e-4, "{:?}", keep.min);
    assert!((keep.max - Vec2::new(11.0, 23.0)).length() < 1e-4, "{:?}", keep.max);
}

/// CollectDependencies (0x007D7180) adds the camera before the links (0x007D7210).
/// FindActorById (0x007D0470) takes the first match and missing targets add nothing.
#[test]
fn camera_and_link_dependencies_keep_order_repeats_and_first_matching_actor() {
    for (ids, camera, links, expected) in [
        (vec![5, 6], 6, vec![], vec![1]),
        (vec![1, 2, 3, 4], 4, vec![3, 2], vec![3, 2, 1]),
        (vec![1, 2], 9, vec![8, 2], vec![1]),
        (vec![1, 2, 2], 2, vec![2], vec![1, 1]),
        (vec![10, 11, 11], 11, vec![99, 10], vec![1, 0]),
    ] {
        let mut targets = vec![None; ids.len()];
        targets[0] = Some(camera);
        let mut actions = vec![vec![]; ids.len()];
        actions[0] = links;
        let deps = actor_dependencies(&ids, &targets, &actions);
        assert_eq!(deps[0], expected, "{ids:?}");
        assert!(deps[1..].iter().all(Vec::is_empty));
    }
}

/// `CutscenePlayer::SortActors` (0x007E2D70) over `CollectDependencies` (0x007D7180): an actor comes after the one
/// its camera aims at and the one it is linked to.
#[test]
fn collect_dependencies_puts_a_camera_target_and_a_link_target_first_in_the_sort() {
    let ids = [1, 2, 3];
    let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![3], vec![], vec![]]);
    let order = sort_actors(&deps, &[false, false, false]);
    assert_eq!(order, vec![1, 2, 0]);
}

/// SortActors (0x007E2D70) selects the first free actor or breaks a cycle with the first remaining one.
/// ListRemoveValue (0x00745230) removes every copy. The first master in the result moves to the front.
#[test]
fn sort_actors_resolves_dependencies_then_promotes_the_first_sorted_master() {
    for (deps, masters, expected) in [
        (vec![vec![1], vec![2], vec![]], vec![false; 3], vec![2, 1, 0]),
        (vec![vec![], vec![], vec![]], vec![false; 3], vec![0, 1, 2]),
        (vec![vec![2], vec![], vec![]], vec![false; 3], vec![1, 2, 0]),
        (vec![vec![1], vec![0], vec![]], vec![false; 3], vec![2, 0, 1]),
        (vec![vec![0], vec![]], vec![false; 2], vec![1, 0]),
        (vec![vec![0]], vec![false], vec![0]),
        (vec![vec![1, 1], vec![], vec![]], vec![false; 3], vec![1, 0, 2]),
        (vec![vec![], vec![2], vec![]], vec![false, true, true], vec![2, 0, 1]),
        (vec![vec![1], vec![], vec![]], vec![false; 3], vec![1, 0, 2]),
    ] {
        assert_eq!(sort_actors(&deps, &masters), expected, "{deps:?}, masters {masters:?}");
    }
}

/// `Stage::GetBounds` (0x007D2170): no places and no cameras is no bounds (0x007D21AD).
#[test]
fn stage_bounds_none_without_points() {
    assert_eq!(stage_bounds(&[], Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), None);
}

/// `Stage::GetBounds` (0x007D2170): each point is the stage's place plus the point turned by the stage's
/// orientation (`RotateVector`, then `ADDPS`), not turned after the move.
#[test]
fn stage_bounds_turns_each_point_then_moves_it() {
    let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
    let (min, max) = stage_bounds(&[Vec3::new(1.0, 0.0, 0.0)], Vec3::new(10.0, 0.0, 0.0), quarter).unwrap();
    assert!(near(min, Vec3::new(9.0, 0.0, -1.0)), "{min:?}");
    assert!(near(max, Vec3::new(11.0, 2.0, 1.0)), "{max:?}");
}

/// `Stage::GetBounds` (0x007D2170): the box is the per-axis minimum and maximum over all the points, each axis on
/// its own.
#[test]
fn stage_bounds_is_the_per_axis_extent_of_all_points() {
    let points = [
        Vec3::new(3.0, -4.0, 0.0),
        Vec3::new(-2.0, 5.0, 1.0),
        Vec3::new(0.0, 0.0, -6.0),
    ];
    let (min, max) = stage_bounds(&points, Vec3::ZERO, Quat::IDENTITY).unwrap();
    assert_eq!(min, Vec3::new(-3.0, -5.0, -7.0));
    assert_eq!(max, Vec3::new(4.0, 6.0, 2.0));
}

/// `Stage::GetBounds` (0x007D2170): the extent is widened by 1.0 on each axis, both ends (0x007D227E..0x007D22A7).
#[test]
fn stage_bounds_widens_by_one_each_side() {
    let (min, max) = stage_bounds(
        &[Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0)],
        Vec3::new(10.0, 0.0, 0.0),
        Quat::IDENTITY,
    )
    .unwrap();
    assert_eq!((min, max), (Vec3::new(9.0, -1.0, -1.0), Vec3::new(15.0, 3.0, 2.0)));
}

/// `Stage::GetBounds` (0x007D2170): the box starts at min 65505 and max -65505 (0x00B07ECC, 0x00B23194), so points
/// all beyond them leave the start in place before the widening.
#[test]
fn stage_bounds_starts_from_plus_minus_65505() {
    let (min, max) = stage_bounds(&[Vec3::new(70000.0, -70000.0, 0.0)], Vec3::ZERO, Quat::IDENTITY).unwrap();
    assert_eq!(min, Vec3::new(65504.0, -70001.0, -1.0));
    assert_eq!(max, Vec3::new(70001.0, -65504.0, 1.0));
}

/// `FindActorByTag` (0x007D0510) returns at the first actor whose name is the tag (0x007D0586), in the array's
/// order, the names compared by `std::operator==` (0x004C0DE0, a `wstring::compare`): exact, with case and
/// whitespace. No actor named the tag, or no actors at all, is no actor (the null at 0x007D059E).
#[test]
fn find_actor_by_tag_0x007d0510_finds_the_first_named_actor() {
    assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "b"), Some(1));
    assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "a"), Some(0));
    assert_eq!(find_actor_by_tag(&["x", "y", "z"], "z"), Some(2));
    let names = ["guard", "Captain"];
    for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard ", "guar", "guards", "c"] {
        assert_eq!(find_actor_by_tag(&names, tag), None, "{tag}");
    }
    assert_eq!(find_actor_by_tag(&names, "Captain"), Some(1));
    assert_eq!(find_actor_by_tag(&[], "a"), None);
    assert_eq!(find_actor_by_tag(&[], ""), None);
}

/// Builds the tag list `move_henchman_actors_to_end` takes.
fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

/// MoveHenchmanActorsToEnd (0x007D7E00) swaps on a smaller tenth unit, which can reverse equal keys.
#[test]
fn henchmen_move_last_and_sort_by_the_unit_after_the_exact_prefix() {
    let cases: &[(&[&str], &[usize])] = &[
        (&["HENCHMAN 1", "a", "HENCHMAN 2", "b"], &[1, 3, 0, 2]),
        (&["a", "b"], &[0, 1]),
        (&["x", "HENCHMAN 1", "HENCHMAN 2", "y", "z"], &[0, 3, 4, 1, 2]),
        (
            &["henchman 1", "HENCHMAN1", "HENCHMAN_1", "HENCHMAN", "HENCHMAN ", "pc"],
            &[0, 1, 2, 3, 5, 4],
        ),
        (&["HENCHMAN 3", "HENCHMAN ", "HENCHMAN 19", "HENCHMAN 2"], &[1, 2, 3, 0]),
        (&["HENCHMAN 2a", "HENCHMAN 2b", "HENCHMAN 1"], &[2, 1, 0]),
    ];
    for &(names, expected) in cases {
        assert_eq!(move_henchman_actors_to_end(&tags(names)), expected, "{names:?}");
    }
}

/// MoveCrustActorsToEnd (0x007D80A0) preserves order within both groups during binding.
#[test]
fn binding_moves_crust_actors_to_the_end_in_order() {
    let cases: &[(&[bool], &[usize])] = &[
        (&[true, false, true, false], &[1, 3, 0, 2]),
        (&[false, false], &[0, 1]),
        (&[true, true], &[0, 1]),
        (&[], &[]),
        (&[false, true, true, false, false], &[0, 3, 4, 1, 2]),
    ];
    for &(crust, expected) in cases {
        assert_eq!(
            bind_order(&vec![String::new(); crust.len()], crust),
            expected,
            "{crust:?}"
        );
    }
}

/// CutscenePlayer::Update (0x007E3D30) runs `MoveCrustActorsToEnd` (0x007E3DDF) over the list
/// `MoveHenchmanActorsToEnd` (0x007E3DD8) left: a crust henchman goes after the henchmen without one, and the
/// henchmen keep their number order.
#[test]
fn move_crust_actors_to_end_0x007d80a0_runs_over_the_henchman_order() {
    let tags: Vec<String> = ["HENCHMAN 1", "a", "HENCHMAN 3", "HENCHMAN 2", "b"]
        .map(String::from)
        .to_vec();
    assert_eq!(bind_order(&tags, &[true, false, false, false, true]), [1, 3, 2, 4, 0]);
}

/// 0x007E0D72, 0x007E0DA5: an actor whose id (+0x1C) is -1 is destroyed and none is answered. The file's id is
/// unsigned (`CutsceneActor::id`); its all-ones value is the -1 the exe compares against.
#[test]
fn add_actor_drops_only_minus_one() {
    assert!(!actor_kept(-1));
    for id in [0, 1, 7, -2, -3, 2, 4, 9, i32::MIN, i32::MAX] {
        assert!(actor_kept(id), "{id}");
    }
}

/// FindActorJumpedToPlaceAt 0x007D0360: of the actors with a JumpToPlace (25) action of the tag begun by the time,
/// the one whose action stops the latest; there is no test against the action's own stop.
#[test]
fn find_actor_jumped_to_place_at_takes_the_latest_stop_among_those_begun() {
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

/// FindActorJumpedToPlaceAt 0x007D0360: the tag is matched exactly (std::operator== at 0x007D041A); a tag differing
/// in case, by a space or as a prefix picks no actor.
#[test]
fn find_actor_jumped_to_place_at_matches_the_tag_exactly() {
    let jumps = vec![
        vec![("Place", 0.0, 4.0)],
        vec![("place ", 0.0, 5.0), ("Plac", 0.0, 6.0)],
    ];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "Place", 1.0), Some(0));
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "place", 1.0), None);
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "Pla", 1.0), None);
}

/// FindActorJumpedToPlaceAt (0x007D0360) takes the last tie, even after the action ends.
#[test]
fn jump_selection_uses_inclusive_start_and_latest_nonnegative_stop() {
    for (jumps, time, expected) in [
        (vec![vec![("a", 2.0, 3.0)]], 2.0, Some(0)),
        (vec![vec![("a", 2.0, 3.0)]], 1.5, None),
        (vec![vec![("a", 2.0, 3.0)]], 100.0, Some(0)),
        (vec![vec![("a", f32::NAN, 3.0)]], 100.0, None),
        (vec![vec![("a", -5.0, -1.0)]], 0.0, None),
        (vec![vec![("a", -5.0, 0.0)]], 0.0, Some(0)),
        (vec![vec![("a", 0.0, 8.0)], vec![("a", 0.0, 2.0)]], 1.0, Some(0)),
        (
            vec![vec![("a", 0.0, 5.0)], vec![("a", 0.0, 5.0)], vec![("a", 0.0, 4.0)]],
            1.0,
            Some(1),
        ),
        (
            vec![
                vec![("a", 0.0, 5.0)],
                vec![("a", 0.0, 5.0)],
                vec![("b", 0.0, 9.0), ("a", 0.0, 5.0)],
            ],
            1.0,
            Some(2),
        ),
        (vec![], 1.0, None),
        (vec![vec![], vec![]], 1.0, None),
        (vec![vec![("a", 2.0, 9.0)]], 1.0, None),
        (
            vec![vec![], vec![("b", 0.0, 7.0)], vec![], vec![("a", 0.0, 1.0)]],
            1.0,
            Some(3),
        ),
    ] {
        assert_eq!(
            find_actor_jumped_to_place_at(&jumps, "a", time),
            expected,
            "{jumps:?} at {time}"
        );
    }
}

/// FindActorById 0x007D0470: the actor whose id (+0x1C, compared at 0x007D04BE) is the one asked for, by its
/// position; the walk runs from the list's front and stops at the first match (0x007D04C1), so of actors sharing an
/// id the first answers; an id no actor has, or an empty list, answers none (0x007D04FB).
#[test]
fn find_actor_by_id_answers_the_actor_of_that_id() {
    let ids = [4, -3, 9, 0];
    assert_eq!(find_actor_by_id(&ids, 9), Some(2));
    assert_eq!(find_actor_by_id(&ids, -3), Some(1));
    assert_eq!(find_actor_by_id(&ids, 0), Some(3));
    assert_eq!(find_actor_by_id(&[1, 6, 2, 6, 6], 6), Some(1));
    assert_eq!(find_actor_by_id(&[1, 2, 3], 4), None);
    assert_eq!(find_actor_by_id(&[1, 2, 3], -1), None);
    assert_eq!(find_actor_by_id(&[], 1), None);
}

/// Fixture: a head-tracking target of any id but 0xEE6B2800.
const OTHER_TARGET: i32 = 9;
/// Fixture: the literal `ApplyHenchmanActions` compares a head-tracking target with.
const COMPARED_LITERAL: u32 = 0xEE6B_2800;

/// 0x007DF1BC: each of the template's actions is added to the henchman, after the actions kept.
#[test]
fn apply_henchman_actions_adds_the_template_after_the_kept_actions() {
    let mut actors = vec![vec![act(ActionKind::PlayAnimation, 'a')], vec![]];
    apply(
        &mut actors,
        HENCHMAN,
        &[act(ActionKind::PlayAnimation, 'h'), act(ActionKind::SpeakLine, 'i')],
    );
    assert_eq!(
        actors[HENCHMAN].iter().map(|a| a.tag).collect::<Vec<_>>(),
        ['a', 'h', 'i'],
        "the template's animation is added after the strip, so it stays"
    );
    assert!(actors[BYSTANDER].is_empty());
}

/// 0x007DF2A8, 0x007DF2B1, 0x007DF2BB: a head-tracking action aimed at 0xEE6B2800 is removed from the henchman and
/// aimed at its id on every other actor; other targets and other types stay; the template's own head-tracking
/// action aimed at it is removed too (the walk follows the adding).
#[test]
fn apply_henchman_actions_retargets_the_henchman_target_to_the_henchman() {
    let mut other_kind = look(HENCHMAN_TARGET, 'd');
    other_kind.kind = OTHER_KIND;
    let mut actors = vec![
        vec![look(HENCHMAN_TARGET, 'a'), look(OTHER_TARGET, 'b')],
        vec![look(HENCHMAN_TARGET, 'c'), other_kind.clone(), look(OTHER_TARGET, 'e')],
    ];
    apply(&mut actors, HENCHMAN, &[look(HENCHMAN_TARGET, 'f')]);
    assert_eq!(actors[HENCHMAN], [look(OTHER_TARGET, 'b')]);
    assert_eq!(
        actors[BYSTANDER],
        [look(HENCHMAN_ID, 'c'), other_kind, look(OTHER_TARGET, 'e')]
    );
    assert_eq!(
        HENCHMAN_TARGET as u32, COMPARED_LITERAL,
        "the literal compared at 0x007DF2B1"
    );
}

/// 0x007DF2A4 and 0x007DF2AA must both match: a head-tracking action aimed elsewhere, and an action of another type
/// holding 0xEE6B2800 where the target sits, are left as they are, on the henchman and on the others.
#[test]
fn apply_henchman_actions_0x007df120_needs_both_the_head_tracking_type_and_the_henchman_target() {
    let other_kind = Act {
        kind: ActionKind::Sound as u8,
        target: HENCHMAN_TARGET,
        tag: 'b',
    };
    let list = vec![look(OTHER_TARGET, 'a'), other_kind];
    let mut actors = vec![list.clone(), list.clone()];
    apply(&mut actors, HENCHMAN, &[]);
    assert_eq!(actors[HENCHMAN], list);
    assert_eq!(actors[BYSTANDER], list);
}

/// 0x007DF12E: no henchman actor, nothing is done.
#[test]
fn apply_henchman_actions_does_nothing_without_a_henchman_actor() {
    let mut actors = vec![vec![look(HENCHMAN_TARGET, 'a')]];
    apply(&mut actors, BYSTANDER, &[look(OTHER_TARGET, 'b')]);
    assert_eq!(actors, [vec![look(HENCHMAN_TARGET, 'a')]]);
}

/// CutscenePlayer::Update 0x007E3D30: state 0 moves the `HENCHMAN ` actors to the end, in the order of their number
/// (`MoveHenchmanActorsToEnd`, 0x007E3DD8), then the crust actors (`MoveCrustActorsToEnd`, 0x007E3DDF); state 1
/// binds in that order and then sorts the list (`SortActors`, 0x007E3F45): each actor after the actors it waits on
/// (the one its camera aims at, its LinkToActor targets), the master first. Every step advances them in the sorted
/// order, so the later actor's camera, subtitle and fog stand, and a linked actor follows its target's place of the
/// same step.
#[test]
fn cutscene_player_update_orders_the_actors_before_any_step() {
    let tags: Vec<String> = ["a", "HENCHMAN 2", "HENCHMAN 1", "c", "m"]
        .iter()
        .map(ToString::to_string)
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

/// While a cut's actors wait for nothing, the player shall step them in the order they were made, the file's,
/// whatever place the henchmen's and the crusts' moves gave them for binding. [CutscenePlayer::SortActors
/// 0x007E2D70: the map's key is the actor's address, 0x007E2DFD; the addresses taken to ascend as the actors are
/// made]
#[test]
fn actors_that_wait_for_nothing_step_in_the_order_they_were_made() {
    let tags: Vec<String> = ["HENCHMAN 1", "a", "crust", "b"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let bind = bind_order(&tags, &[false, false, true, false]);
    assert_eq!(bind, [1, 3, 0, 2], "bound with the henchman and the crust actor last");
    let none = vec![Vec::new(); 4];
    assert_eq!(step_order(&bind, &none, &[false; 4]), [0, 1, 2, 3]);
}
