//! Which creatures the world's pass updates in a frame: the AIMaster's time slice, `World_Update` (0x0064B010) with
//! `AIMaster::LevelList::NextObject` (0x0064AC10), DAOLib dev/TURN_BASED.md, "The throttle is the AIMaster's time slice".
//!
//! There is one list of creatures per AI level (0 to 4; -1 is in none). The pass walks the levels 4, 3, 2, 1, 0 with the
//! budgets 3000, 1200, 480, 192 and 128 microseconds (the table at 0x00B06AFC, read in the exe). In each level the first
//! creature taken always updates; the next ones update, round-robin from a cursor kept across frames, while the time
//! spent in the level (measured by `Clock::Microseconds`) is within the level's budget, less the overruns of the levels
//! before it in the frame (the budget is cut to 0 when that leaves nothing); a level's pass ends when the list wraps to
//! its first creature. In the loading game mode (9) every creature updates once. So a creature updates every frame unless
//! its level's list does not fit the budget; the wolves of a pack (level 1) are the case: a command's calls of
//! `RequestPath` come one per update, so a search that needs three calls takes a few frames more than three.
//!
//! The exe measures real time; here the time an update costs is [`UPDATE_COST_US`], one figure for every creature.
//! INFERRED: it is fitted, not read (vanilla's wolf ordered to MoveToObject mid-team-move had no path for 6 to 7 frames
//! at about 21 frames a second with about nine wolves in level 1: dev #429), and is the one number to change if a
//! measurement of the exe's updates says otherwise.

/// The budget of each level in microseconds, level 0 first (0x00B06AFC to 0x00B06B0C).
pub const LEVEL_BUDGET_US: [i64; 5] = [128, 192, 480, 1200, 3000];

/// What one creature's update costs, in microseconds. INFERRED (see the module).
pub const UPDATE_COST_US: i64 = 50;

/// The lists' cursors (`LevelList` +0x10), kept between frames.
#[derive(Clone, Debug, Default)]
pub struct AiSlice {
    cursors: [usize; 5],
}

impl AiSlice {
    /// `LevelList::NextObject`: the cursor steps on, wrapping, and gives the creature there.
    fn next(&mut self, level: usize, list: &[u32]) -> Option<u32> {
        if list.is_empty() {
            return None;
        }
        let c = (self.cursors[level] + 1) % list.len();
        self.cursors[level] = c;
        Some(list[c])
    }

    /// One frame's pass (`World_Update`): the creatures that update, in the order they do. `lists` holds each level's
    /// creatures (index = level); `cost` is the microseconds a creature's update takes (0 for one the update skips: not
    /// active); `loading` is the loading game mode, where every creature updates once.
    pub fn pass(&mut self, lists: &[Vec<u32>; 5], cost: impl Fn(u32) -> i64, loading: bool) -> Vec<u32> {
        let mut ran = Vec::new();
        let mut overrun = 0_i64;
        for level in (0..5).rev() {
            let list = &lists[level];
            let budget = (LEVEL_BUDGET_US[level] - overrun).max(0);
            let (mut elapsed, mut first_obj) = (0_i64, None);
            let mut first = true;
            loop {
                if !(first || loading || elapsed <= budget) {
                    break;
                }
                let Some(o) = self.next(level, list) else { break };
                if first {
                    first_obj = Some(o);
                } else if Some(o) == first_obj {
                    break;
                }
                ran.push(o);
                elapsed += cost(o);
                first = false;
            }
            // The overrun is counted against the level's own budget, not the reduced one (0x0064B0F8).
            overrun += (elapsed - LEVEL_BUDGET_US[level]).max(0);
        }
        ran
    }
}

/// The creatures of each AI level, in the world's order (the exe's lists are in the order they joined).
pub fn level_lists(world: &crate::world::World) -> [Vec<u32>; 5] {
    let mut lists: [Vec<u32>; 5] = Default::default();
    for id in world.ids() {
        if world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::ObjectType::Creature)
            && let Ok(level) = usize::try_from(crate::party::ai_level(world, id))
            && level < 5
        {
            lists[level].push(id);
        }
    }
    lists
}

/// A creature's update cost for the pass: [`UPDATE_COST_US`] for an active one, nothing for the others (the pass
/// steps over an object whose active byte, +0x2C5, is clear).
pub fn update_cost(world: &crate::world::World, id: u32) -> i64 {
    if world.get(id).is_some_and(|o| o.active) {
        UPDATE_COST_US
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(level: usize, n: u32) -> [Vec<u32>; 5] {
        let mut l: [Vec<u32>; 5] = Default::default();
        l[level] = (1..=n).collect();
        l
    }

    #[test]
    fn a_short_list_updates_every_frame() {
        let mut s = AiSlice::default();
        let l = lists(1, 3);
        for _ in 0..4 {
            let mut ran = s.pass(&l, |_| UPDATE_COST_US, false);
            ran.sort_unstable();
            assert_eq!(ran, vec![1, 2, 3]);
        }
    }

    #[test]
    fn a_long_list_is_served_round_robin_within_the_budget() {
        let mut s = AiSlice::default();
        let l = lists(1, 9);
        // 192 us at 50 each: the first, then the next while the time spent is within 192: four a frame.
        let counts: Vec<usize> = (0..9).map(|_| s.pass(&l, |_| UPDATE_COST_US, false).len()).collect();
        assert!(counts.iter().all(|n| *n == 4), "{counts:?}");
        // Every creature came round in 9 frames' 36 updates: each at least 3 times, none starved.
        let mut seen = [0; 10];
        let mut s = AiSlice::default();
        for _ in 0..9 {
            for o in s.pass(&l, |_| UPDATE_COST_US, false) {
                seen[o as usize] += 1;
            }
        }
        assert!(seen[1..].iter().all(|n| *n == 4), "{seen:?}");
    }

    #[test]
    fn the_first_creature_updates_whatever_the_cost() {
        let mut s = AiSlice::default();
        let l = lists(0, 5);
        assert_eq!(s.pass(&l, |_| 100_000, false).len(), 1);
    }

    #[test]
    fn an_overrun_cuts_the_levels_after_it() {
        let mut s = AiSlice::default();
        let mut l = lists(1, 9);
        l[4] = vec![100];
        // Level 4 costs 3500: 500 over its 3000, so level 1's 192 is cut to 0 and only its first updates.
        let ran = s.pass(&l, |o| if o == 100 { 3500 } else { UPDATE_COST_US }, false);
        assert_eq!(ran.iter().filter(|o| **o != 100).count(), 1);
    }

    #[test]
    fn loading_updates_each_once() {
        let mut s = AiSlice::default();
        let l = lists(1, 9);
        let mut ran = s.pass(&l, |_| UPDATE_COST_US, true);
        ran.sort_unstable();
        assert_eq!(ran, (1..=9).collect::<Vec<_>>());
    }
}
