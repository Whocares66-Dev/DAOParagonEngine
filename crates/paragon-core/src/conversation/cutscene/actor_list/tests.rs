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
use crate::rendering::shadow_maps::CREATED_REACHES;
use crate::rendering::shadow_maps::ShadowReach;

/// The step's times over one action's (start, stop), with nothing else.
fn times_of(start: f32, stop: f32) -> Vec<f32> {
    step_times([(start, stop)], [], PREV, TIME)
}

/// 0x007D8B52..0x007D8B99: a start is taken from `prev <= start` (FCOMPP, `TEST AH, 0x41` / `JP`: equality passes)
/// to `start <= time` (`TEST AH, 0x1` / `JNZ`): both ends included.
#[test]
fn collect_step_times_0x007d8b00_takes_a_start_from_prev_to_time_both_included() {
    assert_eq!(times_of(PREV, 9.0), [PREV, TIME], "a start at prev");
    assert_eq!(times_of(1.5, 9.0), [1.5, TIME]);
    assert_eq!(times_of(TIME, 9.0), [TIME], "a start at time, once");
}

/// 0x007D8B5F, 0x007D8B99: a start before prev or after time is no step time.
#[test]
fn collect_step_times_0x007d8b00_leaves_a_start_outside_the_window() {
    assert_eq!(times_of(0.5, 9.0), [TIME]);
    assert_eq!(times_of(3.0, 9.0), [TIME]);
}

/// 0x007D8C3E..0x007D8C83: a stop has the same window, [prev, time].
#[test]
fn collect_step_times_0x007d8b00_takes_a_stop_from_prev_to_time_both_included() {
    assert_eq!(times_of(-5.0, PREV), [PREV, TIME], "a stop at prev");
    assert_eq!(times_of(-5.0, 1.5), [1.5, TIME]);
    assert_eq!(times_of(-5.0, TIME), [TIME]);
    assert_eq!(times_of(-5.0, 0.5), [TIME], "before prev");
    assert_eq!(times_of(-5.0, 3.0), [TIME], "after time");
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

/// `Actor::CollectDependencies` (0x007D7180): an actor with a camera target depends on the actor of that id
/// (0x007D7188..0x007D71AF); one with none (-1) adds nothing for it.
#[test]
fn collect_dependencies_takes_the_camera_target() {
    let ids = [5, 6];
    let deps = actor_dependencies(&ids, &[Some(6), None], &[vec![], vec![]]);
    assert_eq!(deps, vec![vec![1], vec![]]);
}

/// `Actor::CollectDependencies` (0x007D7180): after the camera target, each action is asked in order (0x007D71B4..
/// 0x007D7206), a LinkToActor adding the actor of its target id (`ActionLinkToActor::CollectDependencies`
/// 0x007D7210, +0x28), so the links follow the camera target in action order.
#[test]
fn collect_dependencies_puts_the_camera_target_before_the_links_in_action_order() {
    let ids = [1, 2, 3, 4];
    let deps = actor_dependencies(
        &ids,
        &[Some(4), None, None, None],
        &[vec![3, 2], vec![], vec![], vec![]],
    );
    assert_eq!(deps[0], vec![3, 2, 1]);
}

/// `Actor::CollectDependencies` (0x007D7180): an id no actor has adds nothing, as a camera target (0x007D71A6) or
/// as a link's target (0x007D7228).
#[test]
fn collect_dependencies_drops_an_id_no_actor_has() {
    let ids = [1, 2];
    let deps = actor_dependencies(&ids, &[Some(9), None], &[vec![8, 2], vec![]]);
    assert_eq!(deps[0], vec![1]);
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

/// `CutscenePlayer::SortActors` (0x007E2D70): each round takes an actor with nothing left to wait for and drops it
/// from the others' lists (0x007E2E41..0x007E2FD8), so a chain comes out target first.
#[test]
fn sort_actors_0x007e2d70_puts_each_actor_after_what_it_depends_on() {
    assert_eq!(sort_actors(&[vec![1], vec![2], vec![]], &[false; 3]), vec![2, 1, 0]);
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the walk stops at the first remaining entry with an empty list
/// (0x007E2E61), so free actors keep their order and a freed one waits behind earlier free ones.
#[test]
fn sort_actors_0x007e2d70_takes_the_first_free_actor() {
    assert_eq!(sort_actors(&[vec![], vec![], vec![]], &[false; 3]), vec![0, 1, 2]);
    assert_eq!(sort_actors(&[vec![2], vec![], vec![]], &[false; 3]), vec![1, 2, 0]);
}

/// `CutscenePlayer::SortActors` (0x007E2D70): when every remaining actor still waits (a cycle, or an actor waiting
/// on itself), the first remaining one is taken (0x007E2ECB/0x007E2F05) and every actor still comes out once.
#[test]
fn sort_actors_0x007e2d70_breaks_a_cycle_with_the_first_remaining_actor() {
    assert_eq!(sort_actors(&[vec![1], vec![0], vec![]], &[false; 3]), vec![2, 0, 1]);
    assert_eq!(sort_actors(&[vec![0], vec![]], &[false; 2]), vec![1, 0]);
    assert_eq!(sort_actors(&[vec![0]], &[false]), vec![0]);
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the placed actor is removed from the lists by value
/// (`ListRemoveValue` 0x00745230 -> `std::list::remove` 0x00744D50, which removes every copy), so an actor that
/// waits twice on one actor is free as soon as that one is placed.
#[test]
fn sort_actors_0x007e2d70_removes_every_copy_of_a_placed_actor() {
    assert_eq!(sort_actors(&[vec![1, 1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
}

/// `CutscenePlayer::SortActors` (0x007E2D70): after the sort, the first Master actor (+0x24) in the sorted order is
/// moved to the front (`RemoveAt`, then `InsertAt` 0, 0x007E2FE6..0x007E3058); a later Master stays where it is.
#[test]
fn sort_actors_0x007e2d70_moves_the_first_master_in_sorted_order_to_the_front() {
    // Sorted: [0, 2, 1]; actor 2 is the first Master in that order, though actor 1 has the lower index.
    assert_eq!(
        sort_actors(&[vec![], vec![2], vec![]], &[false, true, true]),
        vec![2, 0, 1]
    );
}

/// `CutscenePlayer::SortActors` (0x007E2D70): with no Master actor the search runs off the list's end (0x007E2FF9)
/// and the sorted order stands.
#[test]
fn sort_actors_0x007e2d70_keeps_the_sorted_order_with_no_master() {
    assert_eq!(sort_actors(&[vec![1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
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

/// `MoveHenchmanActorsToEnd` (0x007D7E00): each actor whose tag starts `HENCHMAN ` is pushed to the end
/// (0x007D7E88) and removed from its slot (0x007D7E90), so every henchman comes after every other actor.
#[test]
fn move_henchman_actors_to_end_0x007d7e00_puts_henchmen_after_the_rest() {
    let tags = tags(&["HENCHMAN 1", "a", "HENCHMAN 2", "b"]);
    assert_eq!(move_henchman_actors_to_end(&tags), [1, 3, 0, 2]);
    assert_eq!(
        move_henchman_actors_to_end(&self::tags(&["a", "b"])),
        [0, 1],
        "no henchman, nothing moves"
    );
}

/// 0x007D7E95..0x007D7E9E: after a removal the index steps back, so the actor moved up into the slot is checked
/// too; two henchmen side by side both go, and the other actors keep their order.
#[test]
fn move_henchman_actors_to_end_0x007d7e00_keeps_the_others_in_order() {
    let tags = tags(&["x", "HENCHMAN 1", "HENCHMAN 2", "y", "z"]);
    assert_eq!(move_henchman_actors_to_end(&tags), [0, 3, 4, 1, 2]);
}

/// StartsWith (0x004C2E50) with `HENCHMAN `, 9: the prefix is matched case for case and with its space; a tag of
/// just the nine characters matches, one shorter or spelled otherwise stays where it is.
#[test]
fn move_henchman_actors_to_end_0x007d7e00_matches_the_exact_prefix() {
    let tags = tags(&["henchman 1", "HENCHMAN1", "HENCHMAN_1", "HENCHMAN", "HENCHMAN ", "pc"]);
    assert_eq!(move_henchman_actors_to_end(&tags), [0, 1, 2, 3, 5, 4]);
}

/// 0x007D7F4F..0x007D7FD6: the henchmen are put in ascending order of the tag's tenth unit alone; a nine-unit tag
/// reads its terminator there, 0, and comes first; `HENCHMAN 19` goes before `HENCHMAN 2` (its tenth unit is `1`).
#[test]
fn move_henchman_actors_to_end_0x007d7e00_orders_henchmen_by_the_tenth_unit() {
    let tags = tags(&["HENCHMAN 3", "HENCHMAN ", "HENCHMAN 19", "HENCHMAN 2"]);
    assert_eq!(move_henchman_actors_to_end(&tags), [1, 2, 3, 0]);
}

/// 0x007D7FD9: slot i is swapped with each later slot j whose key is strictly smaller, not a stable sort: of `2a`,
/// `2b`, `1`, the `1` swaps with `2a` (the first slot), which lands after `2b`.
#[test]
fn move_henchman_actors_to_end_0x007d7e00_swaps_a_smaller_key_into_place() {
    let tags = tags(&["HENCHMAN 2a", "HENCHMAN 2b", "HENCHMAN 1"]);
    assert_eq!(move_henchman_actors_to_end(&tags), [2, 1, 0]);
}

/// `MoveCrustActorsToEnd` (0x007D80A0): each actor with a crust parent (+0x508 not -1, 0x007D80EA) is pushed to the
/// end (0x007D8113) and removed from its slot (0x007D811B), so they all come after the rest, in the order they had.
#[test]
fn move_crust_actors_to_end_0x007d80a0_puts_crust_actors_after_the_rest() {
    assert_eq!(move_crust_actors_to_end(&[true, false, true, false]), [1, 3, 0, 2]);
    assert_eq!(
        move_crust_actors_to_end(&[false, false]),
        [0, 1],
        "no crust actor, nothing moves"
    );
    assert_eq!(
        move_crust_actors_to_end(&[true, true]),
        [0, 1],
        "all crust, their order kept"
    );
    assert_eq!(move_crust_actors_to_end(&[]), [] as [usize; 0]);
}

/// 0x007D8123: after a removal the index steps back, so the actor moved up into the slot is checked too; crust
/// actors side by side all go, and the others keep their order.
#[test]
fn move_crust_actors_to_end_0x007d80a0_keeps_the_others_in_order() {
    assert_eq!(
        move_crust_actors_to_end(&[false, true, true, false, false]),
        [0, 3, 4, 1, 2]
    );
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
fn add_actor_0x007e0d20_drops_an_actor_of_id_minus_one() {
    assert!(!actor_kept(-1));
    assert!(!actor_kept(u32::MAX.cast_signed()));
    assert!(actor_kept(0x7FFF_FFFF_u32.cast_signed()));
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

/// FindActorJumpedToPlaceAt 0x007D0360: an action counts from its start on (start <= time, the FCOMPP at 0x007D042A
/// takes equality), and still counts after its own stop; a start of NaN never counts.
#[test]
fn find_actor_jumped_to_place_at_counts_an_action_from_its_start_and_past_its_stop() {
    let jumps = vec![vec![("a", 2.0, 3.0)]];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(0));
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.5), None);
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 100.0), Some(0));
    let nan = vec![vec![("a", f32::NAN, 3.0)]];
    assert_eq!(find_actor_jumped_to_place_at(&nan, "a", 100.0), None);
}

/// FindActorJumpedToPlaceAt 0x007D0360: the best stop starts at 0 (0x007D0363), so an action stopping before 0
/// never counts and one stopping at 0 does; a later stop replaces an earlier one whatever the list order.
#[test]
fn find_actor_jumped_to_place_at_takes_the_latest_stop_from_zero() {
    assert_eq!(
        find_actor_jumped_to_place_at(&[vec![("a", -5.0, -1.0)]], "a", 0.0),
        None
    );
    assert_eq!(
        find_actor_jumped_to_place_at(&[vec![("a", -5.0, 0.0)]], "a", 0.0),
        Some(0)
    );
    let jumps = vec![vec![("a", 0.0, 8.0)], vec![("a", 0.0, 2.0)]];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(0));
}

/// FindActorJumpedToPlaceAt 0x007D0360: a stop equal to the best so far replaces it (best <= stop at 0x007D043A),
/// so of tied actors the later in the list wins, and a later action of an earlier actor taking the tie back wins
/// again.
#[test]
fn find_actor_jumped_to_place_at_gives_a_tie_to_the_later() {
    let jumps = vec![vec![("a", 0.0, 5.0)], vec![("a", 0.0, 5.0)], vec![("a", 0.0, 4.0)]];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(1));
    let within = vec![
        vec![("a", 0.0, 5.0)],
        vec![("a", 0.0, 5.0)],
        vec![("b", 0.0, 9.0), ("a", 0.0, 5.0)],
    ];
    assert_eq!(find_actor_jumped_to_place_at(&within, "a", 1.0), Some(2));
}

/// FindActorJumpedToPlaceAt 0x007D0360: with no actor, or no action of the tag begun, it answers none (local_c
/// starts null at 0x007D0371).
#[test]
fn find_actor_jumped_to_place_at_answers_none_when_nothing_counts() {
    assert_eq!(find_actor_jumped_to_place_at(&[], "a", 1.0), None);
    assert_eq!(find_actor_jumped_to_place_at(&[vec![], vec![]], "a", 1.0), None);
    assert_eq!(find_actor_jumped_to_place_at(&[vec![("a", 2.0, 9.0)]], "a", 1.0), None);
}

/// FindActorJumpedToPlaceAt 0x007D0360: the answer is the actor's position in the list it is given (the player's
/// list at +0x1CC), an actor with no matching action keeping its place.
#[test]
fn find_actor_jumped_to_place_at_answers_the_position_in_the_list() {
    let jumps = vec![vec![], vec![("b", 0.0, 7.0)], vec![], vec![("a", 0.0, 1.0)]];
    assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(3));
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

/// Fixture: how close two floats are taken to be equal.
const SLACK: f32 = 1e-4;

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

/// Fixture: a shadow range of a cut.
const RANGE: f32 = 12.0;

/// CutscenePlayer::Load 0x007E219C and ShadowMaps::ResetMatrices 0x00452D1A: the cut's range squared becomes the
/// far reach squared, and the old override is kept for the teardown, which leaves the far reach alone.
#[test]
fn cutscene_player_load_squares_the_shadow_range_into_the_far_reach() {
    let near = CREATED_REACHES.0;
    let mut reach = ShadowReach::default();
    let kept = reach.begin_cut(RANGE + near);
    reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY));
    assert!((reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1 - (RANGE + near)).abs() < SLACK);
    // The teardown puts back the override only: the far reach squared stays what the range made it (nothing in
    // ResetMatrices writes it back), until a level change stores another.
    reach.end_cut(kept);
    assert!((reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1 - (RANGE + near)).abs() < SLACK);
    reach.set_detail_far(CREATED_REACHES.1);
    assert_eq!(
        reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        CREATED_REACHES.1
    );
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
