//! A cut's actors as the player lists them (`CutscenePlayer` +0x1C8): which the file's actors and actions are kept, the
//! order they are bound in and the order they are stepped in, the henchman's actions, what one actor waits for, the
//! times a step visits, and the box a stage covers.
//!
//! In order, as the player is made and bound: an actor of id -1 is dropped and an action of no known type made nothing
//! ([`actor_kept`], [`keep_created_actions`]); the henchmen and the crust actors go to the end of the list
//! ([`bind_order`]); the actors are bound in that order, the henchman's actor taking the cut's henchman actions
//! ([`apply_henchman_actions`]); then the list is rewritten so each actor follows those it depends on, the others in
//! the order they were made ([`step_order`]): the order every step goes through. Each step visits every action's start
//! and stop in its window ([`step_times`]).

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_realign::SEEK_NEAR;
use crate::math::Vec3;

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0 over `Actor::CollectStepTimes`
/// 0x007D8B00): each action's start and stop that lies in [`before`, `t`], once each in the order met, then the `extra`
/// times (an actor's follower pose's end, `+0x4D8 + +0x4D0` (the pose's start, read from the file by the constructor
/// 0x007DFC60, and its clip's length, which `UpdateFollowerAniHack` 0x007D6140 sets) while it has a pose (+0x450) and a
/// positive length: 0x007D8CED; `actor::follower_pose_end`), the whole sorted ascending, and `t` itself added when
/// there is none or the last is more than 1e-4 ([`SEEK_NEAR`], a double, the sum not rounded to a float) below it.
/// `before` is the window's start (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, 0x007DA145..0x007DA154): the time
/// less the step's seconds (`Step`'s `dt`, the clock's
/// [`ClockStep::dt`](crate::conversation::cutscene::clock::ClockStep::dt)), rounded to a float, which each actor's
/// `CollectStepTimes` (0x007D8B00) is given as the time before; a cut's first step is by none (the clock's warm-up), so
/// its window is its time alone. `intervals` are the actions' (start, stop). The head trackings' 1/30 s substeps
/// (0x007D8DF0..0x007D8E8A) are added only in the player's state 5, which no caller enters.
pub fn step_times(
    intervals: impl IntoIterator<Item = (f32, f32)>,
    extra: impl IntoIterator<Item = f32>,
    before: f32,
    t: f32,
) -> Vec<f32> {
    let mut times: Vec<f32> = Vec::new();
    // `Actor::CollectStepTimes` (0x007D8B00) takes a time at the step before too: `prev <= x` (FCOMPP of prev against
    // x, `TEST AH, 0x41` / `JP` at 0x007D8B5C, 0x007D8C48 and 0x007D8D20 let equality through), then `x <= time` (`TEST
    // AH, 0x1` at 0x007D8B96, 0x007D8C80 and 0x007D8D2C); a NaN passes neither.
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
    times.sort_unstable_by(f32::total_cmp);
    // `FADD double [0x00B10B98]` at 0x007DA1B7, the sum compared unrounded with `t` (`FCOMPP`, `TEST AH, 0x41` at
    // 0x007DA1C6).
    if times
        .last()
        .is_none_or(|&last| f64::from(last) + SEEK_NEAR < f64::from(t))
    {
        times.push(t);
    }
    times
}

/// `CutscenePlayer::FindActorById` (0x007D0470): the first actor whose id is `id`.
pub fn find_actor_by_id(ids: &[i32], id: i32) -> Option<usize> {
    ids.iter().position(|&a| a == id)
}

/// `CutscenePlayer::FindActorByTag` (0x007D0510): the first actor whose tag is `tag` (exact).
pub fn find_actor_by_tag(tags: &[&str], tag: &str) -> Option<usize> {
    tags.iter().position(|&a| a == tag)
}

/// `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360): of the actors' JumpToPlace (25) actions with this tag that
/// began by `time` (start <= time), the actor whose action ends the latest (its stop at or past the best so far, from
/// 0, so a later actor wins a tie). `jumps[a]` are actor `a`'s (tag, start, stop).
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

/// `CutscenePlayer::MoveHenchmanActorsToEnd` (0x007D7E00): the actors whose tag starts `HENCHMAN ` go to the end of the
/// list in their order, and those moved are then put in ascending order of the tenth character of the tag (the number;
/// 0 for a tag no longer than nine characters), a smaller one swapped to the front of the rest as the exe's double loop
/// does.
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

/// `CutscenePlayer::MoveCrustActorsToEnd` (0x007D80A0): the actors with a crust parent (+0x508 not -1) go to the end of
/// the list in their order.
pub fn move_crust_actors_to_end(has_crust: &[bool]) -> Vec<usize> {
    let (mut order, crust): (Vec<usize>, Vec<usize>) = (0..has_crust.len()).partition(|&i| !has_crust[i]);
    order.extend(crust);
    order
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the actors in an order where each follows the actors it depends on
/// (`Actor::CollectDependencies` 0x007D7180: a LinkToActor's target; `deps[a]` are the indices actor `a` waits for),
/// each round taking the first actor with none left and removing it from the rest's lists; then the first actor with
/// the flag at +0x24 is moved to the front. The exe keeps the lists in a map keyed by each actor's address (the pointer
/// read from the list at 0x007E2DF2 is stored as the key at 0x007E2DFD and handed to the map's `operator[]`,
/// 0x007E2E01) and walks it from its beginning each round, so "first" is the lowest address, whatever the list's order
/// was: the list is rewritten whole (`actors[output++]`). Here an index stands for the address: the caller gives the
/// actors in ascending address order ([`step_order`]). A cycle takes the first remaining entry in that order
/// (0x007E2ECB).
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
/// (`CameraTarget`, field 5209 read into +0x80 at 0x007E01FD, where it is not -1), then the target of each of its
/// LinkToActor actions (`ActionLinkToActor::CollectDependencies` 0x007D7210, the one action that adds any), each found
/// by id (`FindActorById` 0x007D0470, the first of that id); an id no actor has adds nothing. `ids[a]` is actor `a`'s
/// id, `camera_targets[a]` its camera target and `links[a]` its LinkToActor actions' targets, in its actions' order.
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

/// The order a cut's actors are bound in, as the player's list (+0x1CC) stands when its state 1 binds them
/// (`CutscenePlayer:: Update` 0x007E3D30, state 0 at 0x007E3DD8 and 0x007E3DDF): [`move_henchman_actors_to_end`], then
/// [`move_crust_actors_to_end`] over what that left. `tags[a]` is actor `a`'s mapping tag and `has_crust[a]` whether it
/// has a crust parent; each answer is a list of the actors' indices.
pub fn bind_order(tags: &[String], has_crust: &[bool]) -> Vec<usize> {
    let mut moved = move_henchman_actors_to_end(tags);
    moved.sort_by_key(|&a| has_crust[a]);
    moved
}

/// The order a cut's actors are stepped in: [`sort_actors`] over the actors bound, once the binds are done and nothing
/// is pending (state 1, 0x007E3F45), before any step. Every step advances the actors in this order
/// (`CutscenePlayer::Step` 0x007DD4C0 walks +0x1CC), so where two set the same thing at one time (the active camera,
/// the subtitle, the fog) the later one's stands, and a linked actor reads its target's place after the target has
/// moved. `deps[a]` and `master[a]` are actor `a`'s ([`actor_dependencies`]; `Master`, field 5223 read into +0x24 at
/// 0x007DFFE1).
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

/// A stage's bounds (`Stage::GetBounds` 0x007D2170, `CutscenePlayer::GetStageBounds` 0x007D2CA0 for a stage file whose
/// header reads `GFF V4.0`): the minimum and maximum of every place's and camera's position turned by the stage's
/// orientation and moved by its position, widened by 1.0 on each axis; none for a stage with no place or camera. The
/// initial box is +-65505.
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

/// The target id that marks a head-tracking action as aimed at the cutscene's henchman: the literal 0xEE6B2800
/// `ApplyHenchmanActions` compares each head-tracking action's target (+0x28) with (`CMP dword ptr [EAX + 0x28],
/// 0xee6b2800` at 0x007DF2B1), as a signed word, -0x1194D800.
pub const HENCHMAN_TARGET: i32 = -0x1194_d800;

/// An actor's list as `Actor::CreateAction` (0x007DDAA0) and `Actor::AddAction` (0x007DEAC0) build it from the file: an
/// action whose type byte (field 5300; `kind` reads it, 0 where the field is absent) the switch has no case for makes
/// nothing (the bounds test at 0x007DDB00 and the table's default, both to 0x007DDFAB, [`ActionKind::from_number`]
/// none), and `AddAction` pushes only a made action (0x007DEAD6). The others keep the file's order. A dropped action
/// gives the step no time, no category crossing and no update.
pub fn keep_created_actions<A>(actions: &mut Vec<A>, kind: impl Fn(&A) -> u8) {
    actions.retain(|x| ActionKind::from_number(kind(x)).is_some());
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120), whole, over the actors' action lists (`actors[a]`, the player's
/// +0x1CC vector) with the henchman actor's index and its id (`Actor+0x1C`, the value 0x007DF2C3 stores). `template` is
/// the cut's own henchman list (CutsceneHenchmanActions, +0x230). `kind` reads an action's type byte (+0xC) and
/// `target` a head tracking's target (+0x28), none for another kind. No henchman actor (+0x22C null, 0x007DF12E) does
/// nothing. In order:
/// 1. the henchman's animation actions (type 4, [`ActionKind::PlayAnimation`], the compare at 0x007DF193) are removed
///    from the last down to index 1: the first action is never examined (the loop ends at 0x007DF1AC, and is skipped at
///    0x007DF155 with fewer than two), whatever its type;
/// 2. each template action is added to the henchman's list (`Actor::AddAction` 0x007DEAC0, at 0x007DF205), so it comes
///    after the actions kept; one of a type `CreateAction` (0x007DDAA0) makes nothing of ([`ActionKind::from_number`]
///    none) is not added (`AddAction` pushes only a made action, 0x007DEAD6);
/// 3. then every actor's actions, the henchman's own now included, from the last down: a head-tracking action (type 28,
///    the compare at 0x007DF2A8) whose target is [`HENCHMAN_TARGET`] (0x007DF2B1) is removed from the henchman's own
///    list (0x007DF2BB, taken through `VectorRemoveValue`) and on any other actor aimed at the henchman's id.
pub fn apply_henchman_actions<A: Clone>(
    actors: &mut [Vec<A>],
    henchman: usize,
    henchman_id: i32,
    template: &[A],
    kind: impl Fn(&A) -> u8,
    target: impl Fn(&mut A) -> Option<&mut i32>,
) {
    let Some(own) = actors.get_mut(henchman) else {
        return;
    };
    let mut idx = 0;
    own.retain(|a| {
        let keep = idx == 0 || kind(a) != ActionKind::PlayAnimation as u8;
        idx += 1;
        keep
    });
    own.extend(
        template
            .iter()
            .filter(|x| ActionKind::from_number(kind(*x)).is_some())
            .cloned(),
    );
    for (a, list) in actors.iter_mut().enumerate() {
        for i in (0..list.len()).rev() {
            if kind(&list[i]) != ActionKind::Headtracking as u8 {
                continue;
            }
            let Some(aimed) = target(&mut list[i]).filter(|t| **t == HENCHMAN_TARGET) else {
                continue;
            };
            if a == henchman {
                list.remove(i);
            } else {
                *aimed = henchman_id;
            }
        }
    }
}

/// `CutscenePlayer::AddActor` (0x007E0D20): an actor whose id (+0x1C) is -1 is dropped at once (destroyed, none
/// answered), any other is kept in the list.
pub fn actor_kept(id: i32) -> bool {
    id != -1
}

#[cfg(test)]
mod tests;
