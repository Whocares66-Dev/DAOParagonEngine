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

const STALE_CURSOR: usize = 4;
/// Fixture: the creature ids of a level's list.
const FIXTURE_IDS: [u32; 3] = [10, 11, 12];

/// `LevelList::NextObject` (0x0064AC10): a list with no entries (0x0064AC19, 0x0064AC23) gives none and its cursor
/// (+0x10) stays where it was.
#[test]
fn level_list_next_object_gives_none_for_an_empty_list_and_keeps_the_cursor() {
    let mut s = AiSlice::default();
    s.cursors[2] = 1;
    assert_eq!(s.next_object(2, &[], &|_| true), None);
    assert_eq!(s.cursors[2], 1, "the cursor is not moved");
}

/// `LevelList::NextObject` (0x0064AC10): the cursor steps first, then is read (0x0064AC25), so from a fresh cursor
/// of 0 the calls give the second entry, the third, then wrap to the first (the JL at 0x0064AC2C), round-robin.
#[test]
fn level_list_next_object_steps_through_the_list_in_order_and_wraps() {
    let mut s = AiSlice::default();
    let got: Vec<Option<u32>> = (0..4).map(|_| s.next_object(1, &FIXTURE_IDS, &|_| true)).collect();
    let [a, b, c] = FIXTURE_IDS;
    assert_eq!(got, [Some(b), Some(c), Some(a), Some(b)]);
    assert_eq!(s.cursors[0], 0, "another level's cursor is its own");
}

/// `LevelList::NextObject` (0x0064AC10): a cursor at or past the length goes back to 0, by a compare (0x0064AC2C),
/// not a remainder: a cursor of 4 on a list of 3 gives the first entry, not the second (4 % 3 = 1).
#[test]
fn level_list_next_object_restarts_at_the_first_when_the_cursor_is_past_the_length() {
    let mut s = AiSlice::default();
    s.cursors[1] = STALE_CURSOR;
    assert_eq!(s.next_object(1, &FIXTURE_IDS, &|_| true), Some(FIXTURE_IDS[0]));
    assert_eq!(s.next_object(1, &FIXTURE_IDS, &|_| true), Some(FIXTURE_IDS[1]));
}

/// `LevelList::NextObject` (0x0064AC10): an id without an object (`GetGameObjectById` null, 0x0064AC5D) gives none,
/// but the cursor has stepped onto it, so the next call goes on from the entry after it.
#[test]
fn level_list_next_object_ends_the_pass_for_an_id_without_an_object() {
    let mut s = AiSlice::default();
    let exists = |id: u32| id != FIXTURE_IDS[1];
    assert_eq!(s.next_object(1, &FIXTURE_IDS, &exists), None);
    assert_eq!(s.cursors[1], 1, "the cursor has stepped on");
    assert_eq!(s.next_object(1, &FIXTURE_IDS, &exists), Some(FIXTURE_IDS[2]));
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
            &[(4, LEVEL_BUDGET_US[4] + 100), (3, LEVEL_BUDGET_US[3] - 50)],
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

/// A list within the budget (three at 50 us in level 1's 192) runs whole every frame, the cursor carried from one
/// frame to the next: each creature once a frame, four frames running.
#[test]
fn a_short_list_updates_every_frame() {
    let mut s = AiSlice::default();
    let l = lists(1, 3);
    for _ in 0..4 {
        let mut ran = pass(&mut s, &l, |_| 50, false);
        ran.sort_unstable();
        assert_eq!(ran, vec![1, 2, 3]);
    }
}

#[test]
fn a_long_list_is_served_round_robin_within_the_budget() {
    let mut s = AiSlice::default();
    let l = lists(1, 9);
    // 192 us at 50 each: the clock reads 0, 50, 100, 150 (within) before the first four and 200 (over) before the
    // fifth. Every creature comes round in 9 frames' 36 updates: each 4 times, none starved.
    let mut seen = [0; 10];
    for _ in 0..9 {
        let ran = pass(&mut s, &l, |_| 50, false);
        assert_eq!(ran.len(), 4, "{ran:?}");
        for o in ran {
            seen[o as usize] += 1;
        }
    }
    assert!(seen[1..].iter().all(|n| *n == 4), "{seen:?}");
}

#[test]
fn the_cursor_keeps_its_place_between_frames() {
    let mut s = AiSlice::default();
    let l = lists(1, 9);
    let first = pass(&mut s, &l, |_| 100, false);
    let second = pass(&mut s, &l, |_| 100, false);
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 2);
    assert!(first.iter().all(|o| !second.contains(o)));
}
