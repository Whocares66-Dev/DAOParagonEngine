//! A cut's actors as the player lists them (`CutscenePlayer` +0x1C8): which the file's actors and actions are kept, the
//! order they are bound in and the order they are stepped in, the henchman's actions, what one actor waits for, the times a
//! step visits, and the box a stage covers.
//!
//! In order, as the player is made and bound: an actor of id -1 is dropped and an action of no known type made nothing
//! ([`actor_kept`], [`keep_created_actions`]); the henchmen and the crust actors go to the end of the list
//! ([`bind_order`]); the actors are bound in that order, the henchman's actor taking the cut's henchman actions
//! ([`apply_henchman_actions`]); then the list is rewritten so each actor follows those it depends on, the others in the
//! order they were made ([`step_order`]): the order every step goes through. Each step visits every action's start and stop
//! in its window ([`step_times`]).

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_realign::SEEK_NEAR;
use crate::math::Vec3;

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0 over `Actor::CollectStepTimes` 0x007D8B00):
/// each action's start and stop that lies in [`before`, `t`], once each in the order met, then the `extra` times (an actor's
/// follower pose's end, `+0x4D8 + +0x4D0` (the pose's start, read from the file by the constructor 0x007DFC60, and its clip's length, which
/// `UpdateFollowerAniHack` 0x007D6140 sets) while it has a pose (+0x450) and a positive length: 0x007D8CED; `actor::follower_pose_end`), the whole sorted
/// ascending, and `t` itself added when there is none or the last is more than 1e-4 ([`SEEK_NEAR`], a double, the sum not
/// rounded to a float) below it. `before` is the window's start ([`step_window_start`]). `intervals` are the actions'
/// (start, stop). The head trackings' 1/30 s substeps (0x007D8DF0..0x007D8E8A) are added only in the player's state 5,
/// which no caller enters.
pub fn step_times(
    intervals: impl IntoIterator<Item = (f32, f32)>,
    extra: impl IntoIterator<Item = f32>,
    before: f32,
    t: f32,
) -> Vec<f32> {
    let mut times: Vec<f32> = Vec::new();
    // `Actor::CollectStepTimes` (0x007D8B00) takes a time at the step before too: `prev <= x` (FCOMPP of prev against x,
    // `TEST AH, 0x41` / `JP` at 0x007D8B5C, 0x007D8C48 and 0x007D8D20 let equality through), then `x <= time` (`TEST AH, 0x1`
    // at 0x007D8B96, 0x007D8C80 and 0x007D8D2C); a NaN passes neither.
    let mut add = |x: f32| {
        if before <= x && x <= t && !times.contains(&x) {
            times.push(x);
        }
    };
    for (start, stop) in intervals {
        add(start);
        add(stop);
    }
    extra.into_iter().for_each(&mut add);
    times.sort_by(f32::total_cmp);
    // `FADD double [0x00B10B98]` at 0x007DA1B7, the sum compared unrounded with `t` (`FCOMPP`, `TEST AH, 0x41` at 0x007DA1C6).
    if times
        .last()
        .is_none_or(|&last| f64::from(last) + SEEK_NEAR < f64::from(t))
    {
        times.push(t);
    }
    times
}

/// Where a step's window starts (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, 0x007DA145..0x007DA154): the time less the
/// step's seconds (`Step`'s `dt`, the clock's [`ClockStep::dt`](crate::conversation::cutscene::clock::ClockStep::dt)),
/// rounded to a float, which each actor's `CollectStepTimes`
/// (0x007D8B00) is given as the time before ([`step_times`]' `before`). A cut's first step is by none (the clock's warm-up,
/// [`Clock::update`](crate::conversation::cutscene::clock::Clock::update)), so its window is its time alone.
pub fn step_window_start(t: f32, dt: f32) -> f32 {
    t - dt
}

/// `CutscenePlayer::FindActorById` (0x007D0470): the first actor whose id is `id`.
pub fn find_actor_by_id(ids: &[i32], id: i32) -> Option<usize> {
    ids.iter().position(|&a| a == id)
}

/// `CutscenePlayer::FindActorByTag` (0x007D0510): the first actor whose tag is `tag` (exact).
pub fn find_actor_by_tag(tags: &[&str], tag: &str) -> Option<usize> {
    tags.iter().position(|&a| a == tag)
}

/// `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360): of the actors' JumpToPlace (25) actions with this tag that began by
/// `time` (start <= time), the actor whose action ends the latest (its stop at or past the best so far, from 0, so a later actor
/// wins a tie). `jumps[a]` are actor `a`'s (tag, start, stop).
pub fn find_actor_jumped_to_place_at(jumps: &[Vec<(&str, f32, f32)>], tag: &str, time: f32) -> Option<usize> {
    let (mut best, mut found) = (0.0f32, None);
    for (a, actor) in jumps.iter().enumerate() {
        for &(t, start, stop) in actor {
            if t == tag && start <= time && best <= stop {
                best = stop;
                found = Some(a);
            }
        }
    }
    found
}

/// `CutscenePlayer::MoveHenchmanActorsToEnd` (0x007D7E00): the actors whose tag starts `HENCHMAN ` go to the end of the list in
/// their order, and those moved are then put in ascending order of the tenth character of the tag (the number; 0 for a tag no
/// longer than nine characters), a smaller one swapped to the front of the rest as the exe's double loop does.
pub fn move_henchman_actors_to_end(tags: &[String]) -> Vec<usize> {
    let key = |i: usize| tags[i].encode_utf16().nth(9).unwrap_or(0);
    let (mut order, mut henchmen): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for (i, tag) in tags.iter().enumerate() {
        if tag.starts_with("HENCHMAN ") {
            henchmen.push(i);
        } else {
            order.push(i);
        }
    }
    for i in 0..henchmen.len() {
        for j in i + 1..henchmen.len() {
            if key(henchmen[j]) < key(henchmen[i]) {
                henchmen.swap(i, j);
            }
        }
    }
    order.extend(henchmen);
    order
}

/// `CutscenePlayer::MoveCrustActorsToEnd` (0x007D80A0): the actors with a crust parent (+0x508 not -1) go to the end of the list
/// in their order.
pub fn move_crust_actors_to_end(has_crust: &[bool]) -> Vec<usize> {
    let (mut order, crust): (Vec<usize>, Vec<usize>) = (0..has_crust.len()).partition(|&i| !has_crust[i]);
    order.extend(crust);
    order
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the actors in an order where each follows the actors it depends on
/// (`Actor::CollectDependencies` 0x007D7180: a LinkToActor's target; `deps[a]` are the indices actor `a` waits for), each
/// round taking the first actor with none left and removing it from the rest's lists; then the first actor with the flag at
/// +0x24 is moved to the front. The exe keeps the lists in a map keyed by each actor's address (the pointer read from the
/// list at 0x007E2DF2 is stored as the key at 0x007E2DFD and handed to the map's `operator[]`, 0x007E2E01) and walks it from
/// its beginning each round, so "first" is the lowest address, whatever the list's order was: the list is rewritten whole
/// (`actors[output++]`). Here an index stands for the address: the caller gives the actors in ascending address order
/// ([`step_order`]). A cycle takes the first remaining entry in that order (0x007E2ECB).
pub fn sort_actors(deps: &[Vec<usize>], first_flag: &[bool]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..deps.len()).collect();
    let mut waiting: Vec<Vec<usize>> = deps.to_vec();
    let mut order = Vec::with_capacity(deps.len());
    while !left.is_empty() {
        let at = left.iter().position(|&a| waiting[a].is_empty()).unwrap_or(0);
        let a = left.remove(at);
        order.push(a);
        for w in &mut waiting {
            w.retain(|&d| d != a);
        }
    }
    if let Some(at) = order.iter().position(|&a| first_flag[a]) {
        let a = order.remove(at);
        order.insert(0, a);
    }
    order
}

/// What each actor waits for in [`sort_actors`] (`Actor::CollectDependencies` 0x007D7180): the actor its camera aims at
/// (`CameraTarget`, field 5209 read into +0x80 at 0x007E01FD, where it is not -1), then the target of each of its LinkToActor
/// actions (`ActionLinkToActor::CollectDependencies` 0x007D7210, the one action that adds any), each found by id
/// (`FindActorById` 0x007D0470, the first of that id); an id no actor has adds nothing. `ids[a]` is actor `a`'s id,
/// `camera_targets[a]` its camera target and `links[a]` its LinkToActor actions' targets, in its actions' order.
pub fn actor_dependencies(ids: &[i32], camera_targets: &[Option<i32>], links: &[Vec<i32>]) -> Vec<Vec<usize>> {
    (0..ids.len())
        .map(|a| {
            camera_targets[a]
                .iter()
                .chain(&links[a])
                .filter_map(|&id| find_actor_by_id(ids, id))
                .collect()
        })
        .collect()
}

/// The order a cut's actors are bound in, as the player's list (+0x1CC) stands when its state 1 binds them (`CutscenePlayer::
/// Update` 0x007E3D30, state 0 at 0x007E3DD8 and 0x007E3DDF): [`move_henchman_actors_to_end`], then
/// [`move_crust_actors_to_end`] over what
/// that left. `tags[a]` is actor `a`'s mapping tag and `has_crust[a]` whether it has a crust parent; each answer is a list of
/// the actors' indices.
pub fn bind_order(tags: &[String], has_crust: &[bool]) -> Vec<usize> {
    let moved = move_henchman_actors_to_end(tags);
    let crust: Vec<bool> = moved.iter().map(|&a| has_crust[a]).collect();
    move_crust_actors_to_end(&crust).into_iter().map(|i| moved[i]).collect()
}

/// The order a cut's actors are stepped in: [`sort_actors`] over the actors bound, once the binds are done and nothing is
/// pending (state 1, 0x007E3F45), before any step. Every step advances the actors in this order (`CutscenePlayer::Step`
/// 0x007DD4C0 walks +0x1CC), so where two set the same thing at one time (the active camera, the subtitle, the fog) the
/// later one's stands, and a linked actor reads its target's place after the target has moved. `deps[a]` and `master[a]`
/// are actor `a`'s ([`actor_dependencies`]; `Master`, field 5223 read into +0x24 at 0x007DFFE1).
///
/// The sort takes actors that wait for nothing by ascending address, not by their place in the list, so the moves that
/// made the bind order ([`bind_order`]) decide nothing here: a henchman's or a crust's actor steps where its address
/// puts it. The addresses are taken to ascend in the order the actors were made, which is the file's (`Load` 0x007E1910
/// makes each with `new` in `AddActor` 0x007E0D20, one after another): that order is inferred (the allocator's own code
/// would settle it), and an actor's index (its place among the file's kept actors) stands for its address.
pub fn step_order(bind: &[usize], deps: &[Vec<usize>], master: &[bool]) -> Vec<usize> {
    let mut made: Vec<usize> = bind.to_vec();
    made.sort_unstable();
    let position = |a: usize| made.iter().position(|&b| b == a);
    let waits: Vec<Vec<usize>> = made
        .iter()
        .map(|&a| deps[a].iter().filter_map(|&d| position(d)).collect())
        .collect();
    let first: Vec<bool> = made.iter().map(|&a| master[a]).collect();
    sort_actors(&waits, &first).into_iter().map(|i| made[i]).collect()
}

/// A stage's bounds (`Stage::GetBounds` 0x007D2170, `CutscenePlayer::GetStageBounds` 0x007D2CA0 for a stage file whose header
/// reads `GFF V4.0`): the minimum and maximum of every place's and camera's position turned by the stage's orientation and
/// moved by its position, widened by 1.0 on each axis; none for a stage with no place or camera. The initial box is
/// +-65505.
pub fn stage_bounds(
    points: &[Vec3],
    stage_position: Vec3,
    stage_orientation: crate::math::Quat,
) -> Option<(Vec3, Vec3)> {
    if points.is_empty() {
        return None;
    }
    let (mut min, mut max) = ([65505.0f32; 3], [-65505.0f32; 3]);
    for p in points {
        let moved = (stage_orientation.rotate(*p) + stage_position).to_array();
        for i in 0..3 {
            min[i] = min[i].min(moved[i]);
            max[i] = max[i].max(moved[i]);
        }
    }
    Some((
        Vec3::from_array(min.map(|v| v - 1.0)),
        Vec3::from_array(max.map(|v| v + 1.0)),
    ))
}

/// The target id that marks a head-tracking action as aimed at the cutscene's henchman: the literal 0xEE6B2800 `ApplyHenchmanActions`
/// compares each head-tracking action's target (+0x28) with (`CMP dword ptr [EAX + 0x28], 0xee6b2800` at 0x007DF2B1), as a signed
/// word, -0x1194D800.
pub const HENCHMAN_TARGET: i32 = -0x1194_d800;

/// An actor's list as `Actor::CreateAction` (0x007DDAA0) and `Actor::AddAction` (0x007DEAC0) build it from the file: an action
/// whose type byte (field 5300; `kind` reads it, 0 where the field is absent) the switch has no case for makes nothing (the
/// bounds test at 0x007DDB00 and the table's default, both to 0x007DDFAB, [`ActionKind::from_number`] none), and `AddAction`
/// pushes only a made action (0x007DEAD6). The others keep the file's order. A dropped action gives the step no time, no
/// category crossing and no update.
pub fn keep_created_actions<A>(actions: &mut Vec<A>, kind: impl Fn(&A) -> u8) {
    actions.retain(|x| ActionKind::from_number(kind(x)).is_some());
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120), whole, over the actors' action lists (`actors[a]`, the player's +0x1CC
/// vector) with the henchman actor's index and its id (`Actor+0x1C`, the value 0x007DF2C3 stores). `template` is the cut's own
/// henchman list (CutsceneHenchmanActions, +0x230). `kind` reads an action's type byte (+0xC) and `target` its head-tracking
/// target (+0x28). No henchman actor (+0x22C null, 0x007DF12E) does nothing. In order:
/// 1. the henchman's animation actions (type 4, [`ActionKind::PlayAnimation`], the compare at 0x007DF193) are removed from the last
///    down to index 1: the first action is never examined (the loop ends at 0x007DF1AC, and is skipped at 0x007DF155 with fewer
///    than two), whatever its type;
/// 2. each template action is added to the henchman's list (`Actor::AddAction` 0x007DEAC0, at 0x007DF205), so it comes after the
///    actions kept; one of a type `CreateAction` (0x007DDAA0) makes nothing of ([`ActionKind::from_number`] none) is not added
///    (`AddAction` pushes only a made action, 0x007DEAD6);
/// 3. then every actor's actions, the henchman's own now included, from the last down: a head-tracking action (type 28, the compare
///    at 0x007DF2A8) whose target is [`HENCHMAN_TARGET`] (0x007DF2B1) is removed from the henchman's own list (0x007DF2BB, taken
///    through `VectorRemoveValue`) and on any other actor aimed at the henchman's id.
pub fn apply_henchman_actions<A: Clone>(
    actors: &mut [Vec<A>],
    henchman: usize,
    henchman_id: i32,
    template: &[A],
    kind: impl Fn(&A) -> u8,
    target: impl Fn(&mut A) -> &mut i32,
) {
    let Some(own) = actors.get_mut(henchman) else {
        return;
    };
    for i in (1..own.len()).rev() {
        if kind(&own[i]) == ActionKind::PlayAnimation as u8 {
            own.remove(i);
        }
    }
    own.extend(
        template
            .iter()
            .filter(|x| ActionKind::from_number(kind(*x)).is_some())
            .cloned(),
    );
    for (a, list) in actors.iter_mut().enumerate() {
        for i in (0..list.len()).rev() {
            if kind(&list[i]) != ActionKind::Headtracking as u8 || *target(&mut list[i]) != HENCHMAN_TARGET {
                continue;
            }
            if a == henchman {
                list.remove(i);
            } else {
                *target(&mut list[i]) = henchman_id;
            }
        }
    }
}

/// `CutscenePlayer::AddActor` (0x007E0D20): an actor whose id (+0x1C) is -1 is dropped at once (destroyed, none answered), any
/// other is kept in the list.
pub fn actor_kept(id: i32) -> bool {
    id != -1
}

/// Part of `CutscenePlayer::Load` (0x007E1910): the player's flag +0x11B, set by the constructors, is the cut's field 5012
/// (0x1394) read as a byte, 1 where the file has none (the default at 0x007E20B2, `ReadByte` at 0x007E20CB), and on for any
/// byte but 0 (`SETNZ` at 0x007E20DB, stored at 0x007E20E1). `field` is the file's byte, none for a file without it.
pub fn load_fires_clip_events(field: Option<u8>) -> bool {
    field.is_none_or(|byte| byte != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::actor::follower_pose_end;
    use crate::conversation::cutscene::clock::Clock;
    use crate::conversation::cutscene::tests_support::PREV;
    use crate::conversation::cutscene::tests_support::TIME;
    use crate::conversation::cutscene::tests_support::near;
    use crate::conversation::keep_out::KeepOut;
    use crate::math::Quat;
    use crate::math::Vec2;

    /// The step's times over one action's (start, stop), with nothing else.
    fn times_of(start: f32, stop: f32) -> Vec<f32> {
        step_times([(start, stop)], [], PREV, TIME)
    }

    /// 0x007D8B52..0x007D8B99: a start is taken from `prev <= start` (FCOMPP, `TEST AH, 0x41` / `JP`: equality passes) to
    /// `start <= time` (`TEST AH, 0x1` / `JNZ`): both ends included.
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

    /// 0x007D8B5F, 0x007D8C4B: an unordered compare sets C0, C2 and C3, so a start or stop that is not a number is skipped.
    #[test]
    fn collect_step_times_0x007d8b00_takes_no_time_that_is_not_a_number() {
        assert_eq!(times_of(f32::NAN, f32::NAN), [TIME]);
        assert_eq!(step_times([], [f32::NAN], PREV, TIME), [TIME]);
    }

    /// `VectorContains` (0x007D3830) before every push: a time already there, from another action, the same action or a pose
    /// end, is not added again.
    #[test]
    fn collect_step_times_0x007d8b00_adds_each_time_once() {
        assert_eq!(
            step_times([(1.5, 1.5), (1.5, 1.8), (1.2, 1.8)], [1.2, 1.8], PREV, TIME),
            [1.2, 1.5, 1.8, TIME]
        );
    }

    /// 0x007DA138..0x007DA154: each actor's window starts at the time less `Step`'s seconds, so a step by none (the clock's
    /// warm-up, the cut's first) has its time alone: an action that starts and stops before 0 adds nothing to it.
    #[test]
    fn collect_step_times_0x007da0f0_the_window_starts_at_the_time_less_the_steps_seconds() {
        assert_eq!(step_window_start(TIME, TIME - PREV), PREV);
        let mut clock = Clock::new(30.0, 10.0);
        let first = clock.update(0.5);
        let start = step_window_start(clock.time(), first.dt);
        assert_eq!(start, 0.0, "the warm-up steps by none");
        assert_eq!(step_times([(-1.0, -0.5)], [], start, clock.time()), [0.0]);
        clock.update(0.5);
        let later = clock.update(0.5);
        assert_eq!(
            step_window_start(clock.time(), later.dt),
            0.0,
            "a later step starts where the last one ended"
        );
        assert_eq!(
            step_times([(0.0, 0.2)], [], 0.0, clock.time()),
            [0.0, 0.2, clock.time()]
        );
    }

    /// 0x007DA100..0x007DA15F: every actor adds to one list, in the player's order; a time two actors share is listed once.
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

    /// 0x007DA1B7..0x007DA1C2: the 1e-4 is the double at 0x00B10B98 and the sum is not rounded to a float. 0.9999 plus 1e-4
    /// is below 1 in double, so 1 is added, where the float sum rounds up to 1 and would leave it out.
    #[test]
    fn collect_step_times_0x007da0f0_tests_the_margin_in_double() {
        let last = 0.9999_f32;
        assert!(f64::from(last) + SEEK_NEAR < 1.0);
        assert!(last + 0.0001_f32 >= 1.0, "the float sum would leave the time out");
        assert_eq!(step_times([(last, last)], [], 0.5, 1.0), [last, 1.0]);
    }

    /// 0x007D8CED..0x007D8D48: an actor with a pose and a length above 0 adds its pose's end, its start plus its length, in
    /// the same window as the actions' times, both ends included.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_pose_end_from_prev_to_time() {
        assert_eq!(follower_pose_end(true, 0.5, 1.0), Some(1.5));
        let with_end = |start: f32, length: f32| step_times([], follower_pose_end(true, length, start), PREV, TIME);
        assert_eq!(with_end(1.0, 0.5), [1.5, TIME]);
        assert_eq!(with_end(0.5, 0.5), [PREV, TIME], "an end at prev");
        assert_eq!(with_end(1.5, 0.5), [TIME], "an end at time, once");
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with no stage file it answers false (0x007D2CE8) and writes nothing,
    /// so the box `ShowLine` keeps walkers out of stands as it was.
    #[test]
    fn get_stage_bounds_without_a_stage_file_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), before);
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with a stage file it answers `Stage::GetBounds` with the stage's position
    /// (+0xA0) as the move and its orientation (+0xB0) as the turn (0x007D2CD3..0x007D2CE0), and that becomes the box.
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

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): a stage file with no place or camera gets false from `Stage::GetBounds`,
    /// which it passes on (0x007D2CE5), so the box stands as it was.
    #[test]
    fn get_stage_bounds_of_an_empty_stage_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(stage_bounds(&[], Vec3::new(10.0, 20.0, 0.0), Quat::IDENTITY));
        assert_eq!((keep.min, keep.max), before);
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
    /// 0x007D7206), a LinkToActor adding its target (0x007D7210), so the links follow the camera target in action order.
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

    /// `Actor::CollectDependencies` (0x007D7180): an id no actor has adds nothing, as a camera target (0x007D71A6) or as a
    /// link's target (0x007D7228).
    #[test]
    fn collect_dependencies_drops_an_id_no_actor_has() {
        let ids = [1, 2];
        let deps = actor_dependencies(&ids, &[Some(9), None], &[vec![8, 2], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link adds the actor of its target id (+0x28, `FindActorById`
    /// 0x007D0470) to its actor's dependencies.
    #[test]
    fn link_to_actor_collect_dependencies_adds_the_linked_actor() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![], vec![7]]);
        assert_eq!(deps, vec![vec![], vec![0]]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id no actor has adds nothing (the JZ at 0x007D7228).
    #[test]
    fn link_to_actor_collect_dependencies_adds_nothing_for_a_missing_id() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![9], vec![]]);
        assert_eq!(deps[0], Vec::<usize>::new());
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id two actors share adds the first of them
    /// (`FindActorById` 0x007D0470).
    #[test]
    fn link_to_actor_collect_dependencies_takes_the_first_actor_of_a_shared_id() {
        let ids = [1, 5, 5];
        let deps = actor_dependencies(&ids, &[None, None, None], &[vec![5], vec![], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70) over `CollectDependencies` (0x007D7180): an actor comes after the one its
    /// camera aims at and the one it is linked to.
    #[test]
    fn collect_dependencies_puts_a_camera_target_and_a_link_target_first_in_the_sort() {
        let ids = [1, 2, 3];
        let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![3], vec![], vec![]]);
        let order = sort_actors(&deps, &[false, false, false]);
        assert_eq!(order, vec![1, 2, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): each round takes an actor with nothing left to wait for and drops it from
    /// the others' lists (0x007E2E41..0x007E2FD8), so a chain comes out target first.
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

    /// `CutscenePlayer::SortActors` (0x007E2D70): when every remaining actor still waits (a cycle, or an actor waiting on
    /// itself), the first remaining one is taken (0x007E2ECB/0x007E2F05) and every actor still comes out once.
    #[test]
    fn sort_actors_0x007e2d70_breaks_a_cycle_with_the_first_remaining_actor() {
        assert_eq!(sort_actors(&[vec![1], vec![0], vec![]], &[false; 3]), vec![2, 0, 1]);
        assert_eq!(sort_actors(&[vec![0], vec![]], &[false; 2]), vec![1, 0]);
        assert_eq!(sort_actors(&[vec![0]], &[false]), vec![0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): the placed actor is removed from the lists by value
    /// (`ListRemoveValue` 0x00745230 -> `std::list::remove` 0x00744D50, which removes every copy), so an actor that waits
    /// twice on one actor is free as soon as that one is placed.
    #[test]
    fn sort_actors_0x007e2d70_removes_every_copy_of_a_placed_actor() {
        assert_eq!(sort_actors(&[vec![1, 1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): after the sort, the first Master actor (+0x24) in the sorted order is moved
    /// to the front (`RemoveAt`, then `InsertAt` 0, 0x007E2FE6..0x007E3058); a later Master stays where it is.
    #[test]
    fn sort_actors_0x007e2d70_moves_the_first_master_in_sorted_order_to_the_front() {
        // Sorted: [0, 2, 1]; actor 2 is the first Master in that order, though actor 1 has the lower index.
        assert_eq!(
            sort_actors(&[vec![], vec![2], vec![]], &[false, true, true]),
            vec![2, 0, 1]
        );
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): with no Master actor the search runs off the list's end (0x007E2FF9) and the
    /// sorted order stands.
    #[test]
    fn sort_actors_0x007e2d70_keeps_the_sorted_order_with_no_master() {
        assert_eq!(sort_actors(&[vec![1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `Stage::GetBounds` (0x007D2170): no places and no cameras is no bounds (0x007D21AD).
    #[test]
    fn stage_bounds_none_without_points() {
        assert_eq!(stage_bounds(&[], Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), None);
    }

    /// `Stage::GetBounds` (0x007D2170): each point is the stage's place plus the point turned by the stage's orientation
    /// (`RotateVector`, then `ADDPS`), not turned after the move.
    #[test]
    fn stage_bounds_turns_each_point_then_moves_it() {
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let (min, max) = stage_bounds(&[Vec3::new(1.0, 0.0, 0.0)], Vec3::new(10.0, 0.0, 0.0), quarter).unwrap();
        assert!(near(min, Vec3::new(9.0, 0.0, -1.0)), "{min:?}");
        assert!(near(max, Vec3::new(11.0, 2.0, 1.0)), "{max:?}");
    }

    /// `Stage::GetBounds` (0x007D2170): the box is the per-axis minimum and maximum over all the points, each axis on its own.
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

    /// `Stage::GetBounds` (0x007D2170): a lone point gives the box one each side of it.
    #[test]
    fn stage_bounds_of_a_lone_point() {
        let (min, max) = stage_bounds(&[Vec3::new(2.0, -3.0, 0.5)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!((min, max), (Vec3::new(1.0, -4.0, -0.5), Vec3::new(3.0, -2.0, 1.5)));
    }

    /// `Stage::GetBounds` (0x007D2170): the box starts at min 65505 and max -65505 (0x00B07ECC, 0x00B23194), so points all
    /// beyond them leave the start in place before the widening.
    #[test]
    fn stage_bounds_starts_from_plus_minus_65505() {
        let (min, max) = stage_bounds(&[Vec3::new(70000.0, -70000.0, 0.0)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!(min, Vec3::new(65504.0, -70001.0, -1.0));
        assert_eq!(max, Vec3::new(70001.0, -65504.0, 1.0));
    }

    /// `FindActorByTag` (0x007D0510) returns at the first actor whose name is the tag (0x007D0586), in the array's order.
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_the_first_named_actor() {
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "b"), Some(1));
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "a"), Some(0));
        assert_eq!(find_actor_by_tag(&["x", "y", "z"], "z"), Some(2));
    }

    /// The names are compared by `std::operator==` (0x004C0DE0, a `wstring::compare`): exact, with case and whitespace.
    #[test]
    fn find_actor_by_tag_0x007d0510_compares_exactly() {
        let names = ["guard", "Captain"];
        for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard ", "guar", "guards"] {
            assert_eq!(find_actor_by_tag(&names, tag), None, "{tag}");
        }
        assert_eq!(find_actor_by_tag(&names, "Captain"), Some(1));
    }

    /// No actor named the tag, or no actors at all, is no actor (the null at 0x007D059E).
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_nothing_without_a_name_match() {
        assert_eq!(find_actor_by_tag(&["a", "b"], "c"), None);
        assert_eq!(find_actor_by_tag(&[], "a"), None);
        assert_eq!(find_actor_by_tag(&[], ""), None);
    }

    /// Builds the tag list `move_henchman_actors_to_end` takes.
    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    /// `MoveHenchmanActorsToEnd` (0x007D7E00): each actor whose tag starts `HENCHMAN ` is pushed to the end (0x007D7E88) and
    /// removed from its slot (0x007D7E90), so every henchman comes after every other actor.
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

    /// 0x007D7E95..0x007D7E9E: after a removal the index steps back, so the actor moved up into the slot is checked too; two
    /// henchmen side by side both go, and the other actors keep their order.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_keeps_the_others_in_order() {
        let tags = tags(&["x", "HENCHMAN 1", "HENCHMAN 2", "y", "z"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 3, 4, 1, 2]);
    }

    /// StartsWith (0x004C2E50) with `HENCHMAN `, 9: the prefix is matched case for case and with its space; a tag of just the
    /// nine characters matches, one shorter or spelled otherwise stays where it is.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_matches_the_exact_prefix() {
        let tags = tags(&["henchman 1", "HENCHMAN1", "HENCHMAN_1", "HENCHMAN", "HENCHMAN ", "pc"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 1, 2, 3, 5, 4]);
    }

    /// 0x007D7F4F..0x007D7FD6: the henchmen are put in ascending order of the tag's tenth unit alone; a nine-unit tag reads its
    /// terminator there, 0, and comes first; `HENCHMAN 19` goes before `HENCHMAN 2` (its tenth unit is `1`).
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_orders_henchmen_by_the_tenth_unit() {
        let tags = tags(&["HENCHMAN 3", "HENCHMAN ", "HENCHMAN 19", "HENCHMAN 2"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [1, 2, 3, 0]);
    }

    /// 0x007D7FD9: slot i is swapped with each later slot j whose key is strictly smaller, not a stable sort: of `2a`, `2b`,
    /// `1`, the `1` swaps with `2a` (the first slot), which lands after `2b`.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_swaps_a_smaller_key_into_place() {
        let tags = tags(&["HENCHMAN 2a", "HENCHMAN 2b", "HENCHMAN 1"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [2, 1, 0]);
    }

    /// `MoveCrustActorsToEnd` (0x007D80A0): each actor with a crust parent (+0x508 not -1, 0x007D80EA) is pushed to the end
    /// (0x007D8113) and removed from its slot (0x007D811B), so they all come after the rest, in the order they had.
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

    /// 0x007D8123: after a removal the index steps back, so the actor moved up into the slot is checked too; crust actors side
    /// by side all go, and the others keep their order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_keeps_the_others_in_order() {
        assert_eq!(
            move_crust_actors_to_end(&[false, true, true, false, false]),
            [0, 3, 4, 1, 2]
        );
    }

    /// CutscenePlayer::Update (0x007E3D30) runs `MoveCrustActorsToEnd` (0x007E3DDF) over the list `MoveHenchmanActorsToEnd`
    /// (0x007E3DD8) left: a crust henchman goes after the henchmen without one, and the henchmen keep their number order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_runs_over_the_henchman_order() {
        let tags: Vec<String> = ["HENCHMAN 1", "a", "HENCHMAN 3", "HENCHMAN 2", "b"]
            .map(String::from)
            .to_vec();
        assert_eq!(bind_order(&tags, &[true, false, false, false, true]), [1, 3, 2, 4, 0]);
    }

    /// 0x007E0D72, 0x007E0DA5: an actor whose id (+0x1C) is -1 is destroyed and none is answered.
    #[test]
    fn add_actor_0x007e0d20_drops_an_actor_of_id_minus_one() {
        assert!(!actor_kept(-1));
    }

    /// The file's id is unsigned (`CutsceneActor::id`); its all-ones value is the -1 the exe compares against.
    #[test]
    fn add_actor_0x007e0d20_takes_an_unsigned_all_ones_id_as_minus_one() {
        assert!(!actor_kept(u32::MAX.cast_signed()));
        assert!(actor_kept(0x7FFF_FFFF_u32.cast_signed()));
    }
}

/// The actor list's rules through core's public API.
#[cfg(test)]
mod cutscene_tests {
    use crate::conversation::cutscene::actions::ActionKind;
    use crate::conversation::cutscene::actor_list::HENCHMAN_TARGET;
    use crate::conversation::cutscene::actor_list::find_actor_by_id;
    use crate::conversation::cutscene::tests_support::Act;
    use crate::conversation::cutscene::tests_support::BYSTANDER;
    use crate::conversation::cutscene::tests_support::HENCHMAN;
    use crate::conversation::cutscene::tests_support::HENCHMAN_ID;
    use crate::conversation::cutscene::tests_support::OTHER_KIND;
    use crate::conversation::cutscene::tests_support::act;
    use crate::conversation::cutscene::tests_support::apply;
    use crate::conversation::cutscene::tests_support::look;
    use crate::rendering::shadow_maps::CREATED_REACHES;
    use crate::rendering::shadow_maps::ShadowReach;

    /// FindActorJumpedToPlaceAt 0x007D0360: of the actors with a JumpToPlace (25) action of the tag begun by the time, the one whose
    /// action stops the latest; there is no test against the action's own stop.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_among_those_begun() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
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

    /// FindActorJumpedToPlaceAt 0x007D0360: the tag is matched exactly (std::operator== at 0x007D041A); a tag differing in case,
    /// by a space or as a prefix picks no actor.
    #[test]
    fn find_actor_jumped_to_place_at_matches_the_tag_exactly() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
        let jumps = vec![
            vec![("Place", 0.0, 4.0)],
            vec![("place ", 0.0, 5.0), ("Plac", 0.0, 6.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Place", 1.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "place", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Pla", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: an action counts from its start on (start <= time, the FCOMPP at 0x007D042A takes
    /// equality), and still counts after its own stop; a start of NaN never counts.
    #[test]
    fn find_actor_jumped_to_place_at_counts_an_action_from_its_start_and_past_its_stop() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 2.0, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.5), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 100.0), Some(0));
        let nan = vec![vec![("a", f32::NAN, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&nan, "a", 100.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the best stop starts at 0 (0x007D0363), so an action stopping before 0 never counts and
    /// one stopping at 0 does; a later stop replaces an earlier one whatever the list order.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_from_zero() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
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

    /// FindActorJumpedToPlaceAt 0x007D0360: a stop equal to the best so far replaces it (best <= stop at 0x007D043A), so of tied
    /// actors the later in the list wins, and a later action of an earlier actor taking the tie back wins again.
    #[test]
    fn find_actor_jumped_to_place_at_gives_a_tie_to_the_later() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 0.0, 5.0)], vec![("a", 0.0, 5.0)], vec![("a", 0.0, 4.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(1));
        let within = vec![
            vec![("a", 0.0, 5.0)],
            vec![("a", 0.0, 5.0)],
            vec![("b", 0.0, 9.0), ("a", 0.0, 5.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&within, "a", 1.0), Some(2));
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: with no actor, or no action of the tag begun, it answers none (local_c starts null at
    /// 0x007D0371).
    #[test]
    fn find_actor_jumped_to_place_at_answers_none_when_nothing_counts() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
        assert_eq!(find_actor_jumped_to_place_at(&[], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![], vec![]], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![("a", 2.0, 9.0)]], "a", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the answer is the actor's position in the list it is given (the player's list at
    /// +0x1CC), an actor with no matching action keeping its place.
    #[test]
    fn find_actor_jumped_to_place_at_answers_the_position_in_the_list() {
        use crate::conversation::cutscene::actor_list::find_actor_jumped_to_place_at;
        let jumps = vec![vec![], vec![("b", 0.0, 7.0)], vec![], vec![("a", 0.0, 1.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(3));
    }

    /// FindActorById 0x007D0470: the actor whose id (+0x1C, compared at 0x007D04BE) is the one asked for, by its position.
    #[test]
    fn find_actor_by_id_answers_the_actor_of_that_id() {
        let ids = [4, -3, 9, 0];
        assert_eq!(find_actor_by_id(&ids, 9), Some(2));
        assert_eq!(find_actor_by_id(&ids, -3), Some(1));
        assert_eq!(find_actor_by_id(&ids, 0), Some(3));
    }

    /// FindActorById 0x007D0470: the walk runs from the list's front and stops at the first match (0x007D04C1), so of actors
    /// sharing an id the first answers.
    #[test]
    fn find_actor_by_id_takes_the_first_of_a_shared_id() {
        let ids = [1, 6, 2, 6, 6];
        assert_eq!(find_actor_by_id(&ids, 6), Some(1));
    }

    /// FindActorById 0x007D0470: an id no actor has, or an empty list, answers none (0x007D04FB).
    #[test]
    fn find_actor_by_id_answers_none_for_an_id_no_actor_has() {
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

    /// 0x007DF2A8, 0x007DF2B1, 0x007DF2BB: a head-tracking action aimed at 0xEE6B2800 is removed from the henchman and aimed at its id on
    /// every other actor; other targets and other types stay; the template's own head-tracking action aimed at it is removed too (the
    /// walk follows the adding).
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

    /// 0x007DF2A4 and 0x007DF2AA must both match: a head-tracking action aimed elsewhere, and an action of another type holding
    /// 0xEE6B2800 where the target sits, are left as they are, on the henchman and on the others.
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

    /// CutscenePlayer::Load 0x007E219C and ShadowMaps::ResetMatrices 0x00452D1A: the cut's range squared becomes the far reach squared, and
    /// the old override is kept for the teardown, which leaves the far reach alone.
    #[test]
    fn cutscene_player_load_squares_the_shadow_range_into_the_far_reach() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        let kept = reach.begin_cut(RANGE + near);
        reach.update(near);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        // The teardown puts back the override only: the far reach squared stays what the range made it (nothing in
        // ResetMatrices writes it back), until a level change stores another.
        reach.end_cut(kept);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        reach.set_detail_far(CREATED_REACHES.1);
        assert_eq!(reach.update(near), CREATED_REACHES.1);
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;
    use crate::conversation::cutscene::actor::dispatch_mapped_sounds;

    /// 0x007E20B2: the byte read for field 5012 defaults to 1, so a cut whose file has no such field fires its clips' events.
    #[test]
    fn load_0x007e1910_fires_clip_events_where_the_file_has_no_field() {
        assert!(load_fires_clip_events(None));
    }

    /// 0x007E20D0, 0x007E20DB: a byte of 0 clears the flag the constructor set.
    #[test]
    fn load_0x007e1910_a_zero_byte_stops_the_clip_events() {
        assert!(!load_fires_clip_events(Some(0)));
    }

    /// 0x007E20DB: `SETNZ`, so any byte but 0 sets the flag, not 1 alone.
    #[test]
    fn load_0x007e1910_any_other_byte_fires_the_clip_events() {
        assert!(load_fires_clip_events(Some(1)));
        assert!(load_fires_clip_events(Some(2)));
        assert!(load_fires_clip_events(Some(255)));
    }

    /// The flag Load stores at 0x007E20E1 is the one `DispatchMappedCreatureAnimationSounds` (0x007CE560) tests: a cut whose
    /// file writes 0 dispatches no clip sounds even for a mapped creature, and one without the field does.
    #[test]
    fn load_0x007e1910_a_cut_that_stops_its_events_silences_a_mapped_creature() {
        assert!(!dispatch_mapped_sounds(true, load_fires_clip_events(Some(0))));
        assert!(dispatch_mapped_sounds(true, load_fires_clip_events(None)));
        assert!(!dispatch_mapped_sounds(false, load_fires_clip_events(None)));
    }
}
