use super::*;
use crate::ai::ai_level::tests::unlevelled;
use crate::ai::ai_level::{clear_ai_level, set_ai_level, store_ai_level};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The engine shall make seconds of an update's milliseconds by the double at 0x00AE7118, which holds the float
/// 0.001 widened (bytes 0x3F50624DE0000000), the product rounded to a float once: 5 ms are the float 0x3BA3D70B,
/// one above what the double nearest 0.001 gives, and 3 ms, a tie, round to even. [CCCreature::Update
/// 0x006BE5A1-0x006BE5BE]
#[test]
fn an_updates_seconds_are_its_milliseconds_times_the_float_thousandth_widened() {
    assert_eq!(SECONDS_PER_MS.to_bits(), 0x3F50_624D_E000_0000);
    assert_eq!(secs_of_ms(5.0).to_bits(), 0x3BA3_D70B);
    assert_eq!(secs_of_ms(3.0).to_bits(), 0x3B44_9BA6);
    assert_eq!(secs_of_ms(1000.0), 1.0);
}

/// `Clock::Microseconds` (0x004BFFF0, `EngineServices::GetMicroseconds` 0x004BFF40): the counter times 1,000,000
/// over its frequency, so two reads a known wait apart differ by that wait in microseconds, not in milliseconds or
/// counter ticks.
#[test]
fn clock_microseconds_0x004bfff0_reads_the_real_clock_in_microseconds() {
    /// Fixture: the wait between the two reads, in milliseconds.
    const WAIT_MS: u64 = 30;
    let s = SliceState::default();
    let before = s.now_us();
    std::thread::sleep(std::time::Duration::from_millis(WAIT_MS));
    let elapsed = s.now_us() - before;
    assert!(elapsed >= WAIT_MS as i64 * 1_000, "{elapsed} us for {WAIT_MS} ms");
    assert!(
        elapsed < WAIT_MS as i64 * 1_000_000,
        "{elapsed} us for {WAIT_MS} ms: not microseconds"
    );
}

/// `Clock::Microseconds` (0x004BFFF0) is monotonic: a later read is never smaller, so `World_Update`'s (0x0064B010)
/// `now - t0` against a level's budget is never negative.
#[test]
fn clock_microseconds_0x004bfff0_never_goes_back() {
    let s = SliceState::default();
    let mut last = s.now_us();
    for _ in 0..10_000 {
        let now = s.now_us();
        assert!(now >= last, "{now} after {last}");
        last = now;
    }
}

/// `EngineServices::GetMicroseconds` (0x004BFF40), as `Clock::Microseconds` (0x004BFFF0) returns it: 0 where the
/// counter or its frequency cannot be read; the count scaled to microseconds where they can.
#[test]
fn clock_microseconds_0x004bfff0_is_0_when_the_counter_cannot_be_read() {
    assert_eq!(get_microseconds(None), 0);
    assert_eq!(get_microseconds(Some((5, 0))), 0);
    assert_eq!(get_microseconds(Some((30, 10))), 3_000_000);
}

/// Gives the world a fake clock, which the tests move on as the creatures' updates "cost". Left still, every update
/// costs nothing, so each creature is reached as the rule says whatever the machine's load.
fn fake_clock(w: &mut World) -> std::sync::Arc<std::sync::atomic::AtomicI64> {
    let t = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let c = t.clone();
    w.slice_mut()
        .set_clock(move || c.load(std::sync::atomic::Ordering::Relaxed));
    t
}

/// A frame's pass in which each creature's update costs `cost(id)` microseconds of the fake clock; the ids it ran
/// (but the hero, whom every world has, at the controlled creature's level 4, costing nothing).
fn frame(w: &mut World, clock: &std::sync::atomic::AtomicI64, ms: f32, cost: &dyn Fn(u32) -> i64) -> Vec<u32> {
    let mut ran = Vec::new();
    run_pass(w, ms, false, &mut |w, id| {
        if id != w.hero() {
            ran.push(id);
            clock.fetch_add(cost(id), std::sync::atomic::Ordering::Relaxed);
        }
    });
    ran
}

/// `n` active creatures of the hero's area at `level`.
fn creatures(w: &mut World, level: i32, n: usize) -> Vec<u32> {
    let area = w.place(w.hero()).unwrap().area;
    (0..n)
        .map(|i| {
            let id = w.add(ObjectType::Creature, &format!("c{level}_{i}"), "", area, Vec3::ZERO);
            w.activity_mut(id).unwrap().active = true;
            store_ai_level(w, id, level);
            id
        })
        .collect()
}

/// `World_Update` (0x0064B010) walks the levels from the table's last entry down (0x0064B06B, the pointer moved
/// back 4 and the list back 0x14 a level, 0x0064B1BF-0x0064B1C4): every object of level 4 runs before any of 3, and
/// so on to 0.
#[test]
fn world_update_walks_the_levels_from_4_down_to_0() {
    let mut w = World::default();
    fake_clock(&mut w);
    let by_level: Vec<u32> = (0..4).map(|l| creatures(&mut w, l, 1)[0]).collect();
    let mut ran = Vec::new();
    run_pass(&mut w, 16.0, false, &mut |_, id| ran.push(id));
    let hero = w.hero();
    assert_eq!(
        ran,
        vec![hero, by_level[3], by_level[2], by_level[1], by_level[0]],
        "the hero is the controlled creature, at level 4"
    );
}

/// `World_Update` (0x0064B010) passes by an object whose active byte (+0x2C5) is clear (0x0064B14E, no update) and
/// goes on with the level. It keeps its place: taken first from the cursor, it is the level's first object, so the
/// walk ends when the list comes round to it again (0x0064B141), each of the others run once.
#[test]
fn world_update_passes_an_inactive_object_by_and_goes_on() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let ids = creatures(&mut w, 2, 3);
    w.activity_mut(ids[1]).unwrap().active = false;
    // The cursor steps from 0 before it reads: ids[1] is taken first (and passed by), then ids[2] and ids[0].
    assert_eq!(frame(&mut w, &clock, 16.0, &|_| 0), [ids[2], ids[0]]);
}

/// `World_Update` (0x0064B010) through the world: a level's creatures that fit its budget (three of level 2,
/// costing nothing) are each updated every frame, none skipped, four frames running.
#[test]
fn the_first_creature_of_a_level_updates_every_frame_and_a_short_level_all() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let few = creatures(&mut w, 2, 3);
    for _ in 0..4 {
        frame(&mut w, &clock, 16.0, &|_| 0);
        assert!(few.iter().all(|i| !w.update_skipped(*i)));
    }
}

#[test]
fn a_world_with_no_pass_updates_everyone_with_the_frames_time() {
    let mut w = World::default();
    let ids = creatures(&mut w, 1, 9);
    assert!(ids.iter().all(|i| !w.update_skipped(*i)));
    assert_eq!(w.update_ms(ids[0], 16.0), 16.0);
}

/// The budget is measured in the loop (World_Update 0x0064B010): the updates before a creature are on the clock
/// read before it. Nine creatures of 50 us in level 1's 192: four run (the clock reads 0, 50, 100, 150, then 200),
/// and the fifth is untouched this frame (not due, no time, its ObjectTimer unread) and runs next frame, right
/// after the level's always-run first one, from the cursor where the measurement stopped it
/// (`LevelList::NextObject` 0x0064AC10, +0x10).
#[test]
fn a_budget_spent_after_a_creature_leaves_the_next_for_the_next_frame() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 9);
    let first = frame(&mut w, &clock, 16.0, &|_| 50);
    assert_eq!(first.len(), 4, "{first:?}");
    let next = ids
        .iter()
        .copied()
        .find(|i| !first.contains(i) && *i > first[3])
        .unwrap();
    assert!(w.update_skipped(next) && w.update_ms(next, 16.0) == 0.0);
    let second = frame(&mut w, &clock, 16.0, &|_| 50);
    assert_eq!(
        second[0], next,
        "the next frame begins where this one's budget stopped it"
    );
    assert!(first.iter().all(|o| !second.contains(o)));
}

/// A creature whose update is not taken is not looked at: what a test's `run` is not handed was never begun.
#[test]
fn an_expensive_first_creature_runs_and_cuts_its_level() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let ids = creatures(&mut w, 0, 5);
    assert_eq!(frame(&mut w, &clock, 16.0, &|_| 100_000).len(), 1);
    assert_eq!(ids.iter().filter(|i| !w.update_skipped(**i)).count(), 1);
}

#[test]
fn a_creature_that_skipped_frames_is_given_them_all_at_its_turn() {
    // 0x006FA1D0: the ObjectTimer is the world time since the creature's last update; the first update only sets
    // it.
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 9);
    let mut last: std::collections::HashMap<u32, usize> = Default::default();
    let mut skipped = 0;
    for f in 0..30 {
        let ran = frame(&mut w, &clock, 16.0, &|_| 50);
        for id in &ids {
            if !ran.contains(id) {
                assert_eq!(w.update_ms(*id, 16.0), 0.0, "a skipped creature is given nothing");
                skipped += 1;
                continue;
            }
            let dt = w.update_ms(*id, 16.0);
            match last.insert(*id, f) {
                None => assert_eq!(dt, 0.0, "the first update only sets the timer"),
                Some(before) => assert_eq!(dt, 16.0 * (f - before) as f32, "frame {f}"),
            }
        }
    }
    assert!(skipped > 0, "nine creatures at 50 us do not fit one frame's 192 us");
    assert!(last.len() == 9);
}

/// A level list changes only in `AIMaster::SetAILevel` (0x0064B400, `LevelList::AddUnique` 0x0064B2B0 a
/// `push_back`) and `ClearAILevel` (0x0064B240), in the order of the calls: a placeable joins level 0 as it is made
/// (`SetAILevel(this, 0)` in `CCPlaceable::InitFields`, the call at 0x0074EF7A), so it is listed before any frame,
/// and a creature of a lower id set to that level after it takes its turn behind it.
#[test]
fn set_ai_level_0x0064b400_lists_an_object_at_the_call_in_call_order() {
    let mut w = World::default();
    fake_clock(&mut w);
    let c = unlevelled(&mut w, 1)[0];
    let area = w.place(w.hero()).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    assert!(c < p, "fixture: the creature has the lower id");
    assert_eq!(w.slice().list(0), &[p], "listed as it is made, before any frame");
    store_ai_level(&mut w, c, 0);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert_eq!(w.slice().list(0), &[p, c], "the frame keeps the calls' order");
}

/// `CCObject::SetAILevel` (0x00699FC0) stores the level and touches no list, and nothing in `World_Update`
/// (0x0064B010) lists an object: after the instance read's lone call (0x0069B18B) the object is in no list for the
/// level it holds, this frame and the next, until `AIMaster::SetAILevel` (0x0064B400) moves it.
#[test]
fn world_update_0x0064b010_lists_no_object_the_store_alone_gave_a_level() {
    let mut w = World::default();
    fake_clock(&mut w);
    let c = unlevelled(&mut w, 1)[0];
    let read = crate::world::area::InstanceReactions {
        ai_level: Some(3),
        ..Default::default()
    };
    w.read_instance_reactions(c, &read);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert!(w.slice().list(3).is_empty(), "a frame lists nothing");
    store_ai_level(&mut w, c, 3);
    assert_eq!(w.slice().list(3), &[c]);
}

/// Each class's destructor takes the object off its level's list (`AIMaster::ClearAILevel` 0x0064B240, called by
/// `CCPlaceable`'s 0x00751160, `CCTrigger`'s 0x0079ADD0, `CCAreaOfEffectObject`'s 0x007E5770, `CCCreature`'s
/// 0x006BAFE0 and `CCItem`'s 0x00755F60): a destroyed placeable is off list 0 at once, with no frame between.
#[test]
fn clear_ai_level_0x0064b240_takes_a_destroyed_object_off_its_list_at_once() {
    let mut w = World::default();
    let area = w.place(w.hero()).unwrap().area;
    let kept = w.add(ObjectType::Placeable, "k", "", area, Vec3::ZERO);
    for kind in [ObjectType::Placeable, ObjectType::Trigger] {
        let gone = w.add(kind, "g", "", area, Vec3::ZERO);
        assert_eq!(w.slice().list(0), &[kept, gone], "{kind:?}: listed as it is made");
        w.destroy(gone);
        assert_eq!(w.slice().list(0), &[kept], "{kind:?}");
    }
}

/// `LevelList::AddUnique` (0x0064B2B0), reached through `SetAILevel` (0x0064B400): an object not in the level's
/// list (`VectorIndexOf` 0x0063C4B0 gives -1) is `push_back`ed, after those already there, in their order.
#[test]
fn level_list_add_unique_appends_an_object_not_listed() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    set_ai_level(&mut w, ids[0], 1);
    set_ai_level(&mut w, ids[1], 1);
    assert_eq!(w.slice().list(1), &[ids[0], ids[1]]);
    set_ai_level(&mut w, ids[2], 1);
    assert_eq!(w.slice().list(1), &[ids[0], ids[1], ids[2]]);
}

/// `~CCCreature` (0x006BAFE0) clears the creature's AI level (`AIMaster::ClearAILevel` 0x0064B240, CALL
/// 0x006BB20F): it leaves its level's list as it is destroyed, not at the next frame, and the rest keep their
/// order.
#[test]
fn creature_destructor_0x006bafe0_takes_the_creature_off_its_level_list() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    for id in &ids {
        set_ai_level(&mut w, *id, 1);
    }
    assert_eq!(w.slice().list(1), ids.as_slice(), "fixture: listed");
    w.destroy(ids[1]);
    assert_eq!(w.slice().list(1), &[ids[0], ids[2]]);
}

/// `LevelList::Remove` (0x0064B210), reached through `AIMaster::ClearAILevel` (0x0064B240) as `SetAILevel`
/// (0x0064B400) moves an object to another level: the object listed is erased from its old level's list.
/// `VectorRemoveValue` (0x004E9640) is `std::remove` then `erase`: the objects left keep the order they had.
#[test]
fn level_list_remove_erases_a_listed_object_and_keeps_the_order_of_the_rest() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 4);
    for id in &ids {
        set_ai_level(&mut w, *id, 1);
    }
    w.activity_mut(ids[1]).unwrap().ai_level.lock = false;
    set_ai_level(&mut w, ids[1], 2);
    assert_eq!(w.slice().list(1), &[ids[0], ids[2], ids[3]]);
    assert_eq!(w.slice().list(2), &[ids[1]]);
}

/// `std::remove` (0x0086B2A0) compacts out every element equal to the value: a list holding the object twice loses
/// both.
#[test]
fn level_list_remove_erases_every_copy() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    w.slice_mut().lists[1] = vec![a, b, a, c, a];
    store_ai_level(&mut w, a, 1);
    set_ai_level(&mut w, a, 2);
    assert_eq!(w.slice().list(1), &[b, c]);
    assert_eq!(w.slice().list(2), &[a]);
}

/// `VectorContains` (0x008663A0) answering 0 skips the erase (`JNZ 0x0064B22D`): an object holding a level whose
/// list does not have it leaves that list as it was, and still stores its new level.
#[test]
fn level_list_remove_leaves_the_list_for_an_object_not_in_it() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    set_ai_level(&mut w, ids[0], 1);
    set_ai_level(&mut w, ids[1], 1);
    store_ai_level(&mut w, ids[2], 1);
    set_ai_level(&mut w, ids[2], 2);
    assert_eq!(w.slice().list(1), &[ids[0], ids[1]]);
    assert_eq!(w.slice().list(2), &[ids[2]]);
    assert_eq!(w.activity(ids[2]).unwrap().ai_level.level, 2);
}

/// An object `VectorIndexOf` (0x0063C4B0) finds in the list is not pushed again (`JNZ 0x0064B2CE`): the list keeps
/// its length and order, the object its place. `AddUnique` answers 1 whether it appended or not (0x0064B2CE), so
/// `SetAILevel` (`TEST EBX, EBX` 0x0064B458) always stores the new level through slot 0x150: an object already
/// listed still holds the level.
#[test]
fn level_list_add_unique_leaves_the_list_for_an_object_already_in_it_and_stores_the_level() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    // `a` holds no level (so `ClearAILevel` takes it from no list) yet is listed at level 2.
    w.slice_mut().lists[2] = vec![b, a, c];
    set_ai_level(&mut w, a, 2);
    assert_eq!(w.slice().list(2), &[b, a, c]);
    assert_eq!(w.activity(a).unwrap().ai_level.level, 2);
}

/// The `ObjectTimer` is the world time since the creature's own last update (0x006FA1D0), whatever kept the update
/// from running: a creature that left the AI levels for a while is handed all of it at its next update; an inactive
/// one none of its inactive time (`SetActive` sets the timer again as it is reactivated), and is passed by
/// (0x0064B12F).
#[test]
fn time_off_the_pass_is_handed_back_but_inactive_time_is_not() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 2);
    let (away, asleep) = (ids[0], ids[1]);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert!(ids.iter().all(|i| w.update_ms(*i, 16.0) == 16.0));
    clear_ai_level(&mut w, away);
    w.activity_mut(asleep).unwrap().active = false;
    for _ in 0..3 {
        let ran = frame(&mut w, &clock, 16.0, &|_| 0);
        assert!(ran.is_empty() && w.update_skipped(away) && w.update_ms(asleep, 16.0) == 0.0);
    }
    store_ai_level(&mut w, away, 1);
    w.activity_mut(asleep).unwrap().active = true;
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert_eq!(w.update_ms(away, 16.0), 64.0);
    assert_eq!(w.update_ms(asleep, 16.0), 16.0);
}

/// `ObjectTimer::Update` (0x006FA1D0) keeps only `SubtractTimes`' milliseconds (outMs to +8 at 0x006FA252): a
/// creature's update after a world-timer day and 250 ms is given 250, in the pass and out of it alike.
#[test]
fn object_timer_update_0x006fa1d0_drops_whole_days() {
    let mut w = World::default();
    fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 2);
    let (in_pass, out_of_turn) = (ids[0], ids[1]);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert_eq!(w.update_ms(in_pass, 16.0), 0.0, "the first update only sets the timer");
    // Held from here, so that only the out-of-turn call reads its timer.
    w.insert_frozen(out_of_turn);
    run_pass(
        &mut w,
        (crate::world::state::timer::DAY_MS + 250) as f32,
        false,
        &mut |_, _| {},
    );
    assert_eq!(w.update_ms(in_pass, 16.0), 250.0);
    assert_eq!(w.object_timer_update(out_of_turn), 250.0);
    assert_eq!(
        w.object_timer_update(out_of_turn),
        0.0,
        "set again: the next counts from here"
    );
}

/// `ObjectTimer::Update` (0x006FA1D0) hands out whole milliseconds of the world clock, and `UpdateMovement`
/// (0x006BB890) truncates its dt with `ftol` (0x006BB8B9): a frame of 16.9 ms gives 16, and the fraction is not
/// lost across frames.
#[test]
fn the_update_is_given_whole_milliseconds_and_keeps_the_fraction() {
    assert_eq!(ms_of(0.0169), 16.0);
    let mut w = World::default();
    fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 1);
    // Frames of 16.5 ms (exact in binary): the clock reads 16.5, 33, 49.5, ...; the update is given 17, 16, 17, ...
    run_pass(&mut w, 16.5, false, &mut |_, _| {});
    let given: Vec<f32> = (0..10)
        .map(|_| {
            run_pass(&mut w, 16.5, false, &mut |_, _| {});
            w.update_ms(ids[0], 16.5)
        })
        .collect();
    assert!(given.iter().all(|ms| ms.fract() == 0.0), "{given:?}");
    assert!(given.contains(&16.0) && given.contains(&17.0), "{given:?}");
    // The clock at 181.5 against the first reading's 16.5: 181 - 16, none of the halves lost.
    assert_eq!(given.iter().sum::<f32>(), 165.0);
}

#[test]
fn a_held_world_updates_no_creature_and_keeps_the_time() {
    let mut w = World::default();
    fake_clock(&mut w);
    let ids = creatures(&mut w, 1, 2);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    w.set_paused(true);
    assert!(!begin_frame(&mut w, 16.0, false) && next_creature(&mut w).is_none());
    assert!(ids.iter().all(|i| w.update_skipped(*i)));
    w.set_paused(false);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    // The held frame took no time: the next update is given the one frame since the last.
    assert!(ids.iter().all(|i| w.update_ms(*i, 16.0) == 16.0));
}

/// The profile (`PARAGON_SLICE_PROFILE`) tells what the pass did: per level how many it reached of how many and the
/// microseconds measured against the budget left after the levels before it; a named part is reported.
#[test]
fn the_profile_reports_what_the_pass_measured_and_reached() {
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    w.slice_mut().set_profiling(true);
    let wolves = creatures(&mut w, 1, 9);
    let boss = creatures(&mut w, 4, 1)[0];
    // The boss's update costs 3100 us, 100 over level 4's budget, all of it a search timed as a part too.
    let mut ran = Vec::new();
    run_pass(&mut w, 16.0, false, &mut |w, id| {
        ran.push(id);
        let _p = (id == boss).then(|| w.slice().time_part(boss, "search"));
        let us = if id == boss { 3100 } else { 50 };
        clock.fetch_add(us, std::sync::atomic::Ordering::Relaxed);
    });
    let r = w.slice().report().unwrap().clone();
    assert_eq!(r.levels[4].charged_us, 3100);
    // Level 1 is left 92 of its 192 us: at 50 each two are reached.
    assert_eq!(
        (r.levels[1].listed, r.levels[1].budget_us, r.levels[1].reached),
        (9, 92, 2)
    );
    assert_eq!(r.levels[1].charged_us, 100);
    let reached = wolves.iter().filter(|i| ran.contains(i)).count();
    assert_eq!(reached, r.levels[1].reached, "the report agrees with the pass");
    let b = r.creatures.iter().find(|c| c.id == boss).unwrap();
    assert_eq!(b.parts, vec![("search", 3100)]);
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    let r = w.slice().report().unwrap();
    assert_eq!(r.levels[4].charged_us, 0);
    assert_eq!(r.levels[1].budget_us, LEVEL_BUDGET_US[1]);
    assert_eq!(r.levels[1].reached, wolves.len());
    let listed: usize = r.levels.iter().map(|level| level.listed).sum();
    assert_eq!(r.creatures.len(), listed);
    assert!(r.creatures.iter().all(|c| c.parts.is_empty()));
    let order = w.slice().order();
    assert!(r.creatures.iter().all(|c| c.reached == order.contains(&c.id)));

    // Not profiling: no part is timed and no report kept.
    w.slice_mut().set_profiling(false);
    assert!(w.slice().time_part(boss, "search").is_none());
    run_pass(&mut w, 16.0, false, &mut |_, _| {});
    assert!(w.slice().report().is_none());
}

#[test]
fn cheap_creatures_do_not_starve_a_costly_one() {
    // Sixty creatures at 2 us and a wolf at 40 in level 1: the wolf is reached every frame or two.
    let mut w = World::default();
    let clock = fake_clock(&mut w);
    creatures(&mut w, 1, 60);
    let wolf = creatures(&mut w, 1, 1)[0];
    let mut gaps = Vec::new();
    let mut last = None;
    for f in 0..60 {
        let ran = frame(&mut w, &clock, 50.0, &|id| if id == wolf { 40 } else { 2 });
        if ran.contains(&wolf) {
            if let Some(l) = last {
                gaps.push(f - l);
            }
            last = Some(f);
        }
    }
    assert!(gaps.iter().all(|g| *g <= 2), "{gaps:?}");
}

// The conversation, flow, and command fixtures still call slice_mut().object_timer_update().
// Route them through the real holder lookup without giving SliceState a second clock.
pub(crate) struct FixtureSlice<'a>(&'a mut World);

impl World {
    pub(crate) fn slice_mut(&mut self) -> FixtureSlice<'_> {
        FixtureSlice(self)
    }
}

impl std::ops::Deref for FixtureSlice<'_> {
    type Target = SliceState;
    fn deref(&self) -> &SliceState {
        self.0.slice()
    }
}

impl std::ops::DerefMut for FixtureSlice<'_> {
    fn deref_mut(&mut self) -> &mut SliceState {
        self.0.scheduler_mut()
    }
}

impl FixtureSlice<'_> {
    pub(crate) fn object_timer_update(&mut self, id: u32) -> f32 {
        self.0.object_timer_update(id)
    }
}

#[test]
fn placeable_timer_follows_rekey_but_never_a_reused_id() {
    let mut w = World::default();
    let id = w.add(ObjectType::Placeable, "", "", w.module(), Vec3::ZERO);
    assert!(w.part::<ObjectSliceTimer>(id).is_none());
    assert_eq!(w.object_timer_update(id), 0.0);
    let new = id + 100;
    w.rekey(id, new);
    assert!(begin_frame(&mut w, 12.75, false));
    assert_eq!(w.object_timer_update(new), 12.0);
    assert!(begin_frame(&mut w, 3.5, false));
    w.destroy(new).unwrap();
    assert_eq!(
        w.add_as(Some(new), ObjectType::Placeable, "", "", w.module(), Vec3::ZERO),
        new
    );
    assert_eq!(w.object_timer_update(new), 0.0, "recreated before the next frame");
}

#[test]
fn initialized_timers_and_clock_transfer_but_the_query_stays_local() {
    fn incoming(ms: f32) -> World {
        let mut w = World::default();
        let id = w.hero();
        assert!(begin_frame(&mut w, ms, false));
        assert_eq!(w.object_timer_update(id), 0.0);
        assert!(begin_frame(&mut w, 7.5, false));
        w
    }
    let mut ecs = bevy_ecs::world::World::new();
    World::install(&mut ecs);
    let w = incoming(10.75).move_into(&mut ecs);
    let id = w.hero();
    assert_eq!(w.object_timer_update(id), 8.0);
    assert!(begin_frame(w, 50.0, false));
    w.unload_module(incoming(1.0));
    assert!(begin_frame(w, 1.0, false));
    assert_eq!(w.object_timer_update(id), 8.0);
    let entity = w.entity_of(id).unwrap();
    w.ecs_mut()
        .entity_mut(entity)
        .insert(bevy_ecs::entity_disabling::Disabled);
    w.activity_mut(id).unwrap().active = false;
    assert!(begin_frame(w, 42.0, false));
    w.activity_mut(id).unwrap().active = true;
    assert!(begin_frame(w, 3.0, false));
    assert_eq!(w.object_timer_update(id), 3.0);
}
