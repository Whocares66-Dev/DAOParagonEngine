use super::*;

/// Lists with `n` creatures, ids 1 to `n`, at `level`.
fn lists(level: usize, n: u32) -> [Vec<u32>; LEVELS] {
    let mut l: [Vec<u32>; LEVELS] = Default::default();
    l[level] = (1..=n).collect();
    l
}

/// One frame's pass of `World_Update`'s walk against a test's clock, which each creature's update moves on by
/// `cost(o)` microseconds: the creatures it runs, in its order. `loading` is the loading game mode, where every
/// creature updates once.
fn pass(s: &mut AiSlice, l: &[Vec<u32>; LEVELS], cost: impl Fn(u32) -> i64, loading: bool) -> Vec<u32> {
    let now = std::cell::Cell::new(0);
    let mut walk = Walk::new(loading);
    let mut ran = Vec::new();
    while let Some(o) = walk.next(s, l, &mut || now.get(), &|_| true, &mut |_, _| {}) {
        ran.push(o);
        now.set(now.get() + cost(o));
    }
    ran
}

/// AIMaster::LevelList::NextObject (0x0064AC10) advances before looking up
/// an object, even on a miss. Only an empty list leaves the cursor unchanged.
#[test]
fn next_object_advances_each_level_independently_and_wraps_on_shrink() {
    let ids = [10, 11, 12];
    for (start, first_list, missing, expected) in [
        (0, &ids[..], None, [Some(11), Some(12), Some(10), Some(11)]),
        (1, &[], None, [None, Some(12), Some(10), Some(11)]),
        (4, &ids, None, [Some(10), Some(11), Some(12), Some(10)]),
        (0, &ids, Some(11), [None, Some(12), Some(10), None]),
    ] {
        let mut s = AiSlice::default();
        s.cursors[1] = start;
        let got = [first_list, &ids, &ids, &ids].map(|list| s.next_object(1, list, &|id| Some(id) != missing));
        assert_eq!(
            got, expected,
            "start {start}, first {first_list:?}, missing {missing:?}"
        );
        assert_eq!(s.next_object(0, &ids, &|_| true), Some(11));
    }
}

/// One frame of `World_Update`'s walk (0x0064B010): how many of a level's creatures (ids under 100) run, given lone
/// creatures (ids 100 on) on the levels above it with their own costs; where the whole level runs, each of its
/// creatures runs exactly once.
#[test]
fn world_update_0x0064b010_runs_a_level_within_its_budget_less_the_carry() {
    struct Case {
        name: &'static str,
        level: usize,
        listed: u32,
        each: i64,
        /// Lone creatures on the levels above: (level, cost).
        above: &'static [(usize, i64)],
        loading: bool,
        ran: usize,
    }
    let case = |name: &'static str,
                level: usize,
                listed: u32,
                each: i64,
                above: &'static [(usize, i64)],
                loading: bool,
                ran: usize| Case {
        name,
        level,
        listed,
        each,
        above,
        loading,
        ran,
    };
    let cases = [
        case("a short list updates whole", 1, 3, 50, &[][..], false, 3),
        // Budget 192; each costs 100: the second is taken at 100 (within), the third at 200 (over): two run.
        case(
            "the clock is read before the creature, so the one that crosses the budget still runs",
            1,
            9,
            100,
            &[],
            false,
            2,
        ),
        case(
            "the first creature updates whatever the cost",
            0,
            5,
            100_000,
            &[],
            false,
            1,
        ),
        case(
            "a free creature takes no budget, so a whole level updates",
            1,
            9,
            0,
            &[],
            false,
            9,
        ),
        // Exactly 192 us is still in budget at 0x0064B010.
        case("the budget is inclusive", 1, 9, 96, &[], false, 3),
        case("loading updates each once", 1, 9, 50, &[], true, 9),
        // Level 4 costs 3500: 500 over its 3000, so level 1's 192 is cut to 0 and only its first updates.
        case("an overrun cuts the levels after it", 1, 9, 50, &[(4, 3500)], false, 1),
        // Level 4 costs 3100: 100 over. Level 1's budget is 192 - 100 = 92: at 50 each the clock reads 0, 50, 100.
        case(
            "the overrun is carried whole and cuts a level only by what is over",
            1,
            9,
            50,
            &[(4, 3100)],
            false,
            2,
        ),
        // Under its budget a level carries nothing: 2900 costs the next level its whole 192 (four at 50).
        case(
            "a level under its budget carries nothing",
            1,
            9,
            50,
            &[(4, 2900)],
            false,
            4,
        ),
        // Level 4 over by 100, level 3 (1200) over by 200: level 1's 192 is cut to 0 (negative budgets are 0).
        case(
            "the overruns of several levels add up",
            1,
            9,
            50,
            &[(4, 3100), (3, 1400)],
            false,
            1,
        ),
        // `World_Update` (0x0064B010) cuts a level's overrun against its full table budget, not the budget the
        // carry left it (0x0064B1B5 `SUB EAX, [ECX]`, the table's entry): level 4 runs 100 over its 3000, so level
        // 3 is left 1100 of its 1200; it spends 1150, over what it was left but within its table's 1200, and adds
        // nothing to the carry. Level 1 is cut by the 100 alone: 92 of its 192, at 50 each the clock reads 0, 50,
        // 100, so two run (not one, as a carry of 150 would leave).
        case(
            "a level's overrun is counted against its full budget",
            1,
            9,
            50,
            &[(4, 3100), (3, 1150)],
            false,
            2,
        ),
    ];
    for case in cases {
        let mut l = lists(case.level, case.listed);
        for (i, (level, _)) in case.above.iter().enumerate() {
            l[*level] = vec![100 + i as u32];
        }
        let cost = |o: u32| o.checked_sub(100).map_or(case.each, |i| case.above[i as usize].1);
        let ran = pass(&mut AiSlice::default(), &l, cost, case.loading);
        assert_eq!(
            ran.iter().filter(|o| **o < 100).count(),
            case.ran,
            "{}: {ran:?}",
            case.name
        );
        if case.ran == case.listed as usize {
            let mut level: Vec<u32> = ran.iter().copied().filter(|o| *o < 100).collect();
            level.sort_unstable();
            assert_eq!(level, (1..=case.listed).collect::<Vec<_>>(), "{}: each once", case.name);
        }
    }
}

/// AIMaster::UpdateObjects (0x0064B010) stops at the repeated first object
/// or when the elapsed time exceeds the level budget. The cursor persists.
#[test]
fn level_one_resumes_the_round_robin_after_each_frame() {
    for (count, cost, expected) in [
        (3, 50, &[&[2, 3, 1][..], &[3, 1, 2], &[1, 2, 3], &[2, 3, 1]][..]),
        (9, 100, &[&[2, 3], &[4, 5]]),
        // At 50 us each, four run per frame. In nine frames each runs four times.
        (
            9,
            50,
            &[
                &[2, 3, 4, 5],
                &[6, 7, 8, 9],
                &[1, 2, 3, 4],
                &[5, 6, 7, 8],
                &[9, 1, 2, 3],
                &[4, 5, 6, 7],
                &[8, 9, 1, 2],
                &[3, 4, 5, 6],
                &[7, 8, 9, 1],
            ],
        ),
    ] {
        let mut s = AiSlice::default();
        let l = lists(1, count);
        for &order in expected {
            assert_eq!(pass(&mut s, &l, |_| cost, false), order, "{count} at {cost} us");
        }
    }
}

/// A loading pass has no time limit. Removing the object that would have ended this level must still allow the
/// next level to run, including the object if its turn moved it there.
#[test]
fn loading_continues_on_the_lower_level_after_the_first_object_moves_there() {
    let mut l = lists(1, 3);
    let mut slice = AiSlice::default();
    let mut walk = Walk::new(true);
    let mut next = |lists: &[Vec<u32>; LEVELS]| walk.next(&mut slice, lists, &mut || 0, &|_| true, &mut |_, _| {});
    assert_eq!(next(&l), Some(2));
    let moved = l[1].remove(1);
    l[0].push(moved);
    // Removal keeps the cursor at 1, so advancing wraps to index 0. The repeated 1 must not run again.
    assert_eq!(next(&l), Some(1));
    assert_eq!(next(&l), Some(3));
    assert_eq!(next(&l), Some(2));
    assert_eq!(next(&l), None);
}

/// A later turn removes the first object. The cursor now steps over 4. It is still due when the walk reaches 3
/// a second time. Ending on that first repetition would lose its turn.
#[test]
fn loading_finds_unvisited_objects_after_the_cursor_wraps_without_the_first() {
    let mut l = lists(0, 5);
    let mut slice = AiSlice::default();
    let mut walk = Walk::new(true);
    let mut next = |lists: &[Vec<u32>; LEVELS]| walk.next(&mut slice, lists, &mut || 0, &|_| true, &mut |_, _| {});
    assert_eq!(next(&l), Some(2));
    assert_eq!(next(&l), Some(3));
    l[0].remove(1);
    assert_eq!(next(&l), Some(5));
    assert_eq!(next(&l), Some(1));
    assert_eq!(next(&l), Some(4));
    assert_eq!(next(&l), None);
}

/// SetAILevel can append a creature to its own list. With the first object still listed, the native cursor can
/// encounter another object twice before wrapping to the first. New entries also get a turn on that pass.
#[test]
fn loading_keeps_the_live_order_until_the_first_object_returns() {
    let mut l = lists(0, 4);
    let mut slice = AiSlice::default();
    let mut walk = Walk::new(true);
    let mut next = |lists: &[Vec<u32>; LEVELS]| walk.next(&mut slice, lists, &mut || 0, &|_| true, &mut |_, _| {});
    assert_eq!(next(&l), Some(2));
    assert_eq!(next(&l), Some(3));
    let moved = l[0].remove(2);
    l[0].extend([moved, 5]);
    assert_eq!(next(&l), Some(3));
    assert_eq!(next(&l), Some(5));
    assert_eq!(next(&l), Some(1));
    assert_eq!(next(&l), None);
    assert_eq!(slice.cursors[0], 1);
}
