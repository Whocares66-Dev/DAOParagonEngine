//! Round-robin level cursors and the per-frame budget walk.

use super::{LEVEL_BUDGET_US, LEVELS};

/// The lists' cursors (`LevelList` +0x10), kept between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct AiSlice {
    cursors: [usize; LEVELS],
}

impl AiSlice {
    /// `LevelList::NextObject` (0x0064AC10): the cursor steps on and is kept where it is below the list's length, else
    /// it goes back to 0 (0x0064AC2C: a compare, not a remainder, so a cursor left past a list that has since shrunk
    /// restarts at the first); gives the creature there, or none where `exists` finds no object for the id
    /// (`GetGameObjectById` null at 0x0064AC5D: the function returns 0 and the level's pass ends).
    fn next_object(&mut self, level: usize, list: &[u32], exists: &dyn Fn(u32) -> bool) -> Option<u32> {
        if list.is_empty() {
            return None;
        }
        let stepped = self.cursors[level] + 1;
        let c = if stepped < list.len() { stepped } else { 0 };
        self.cursors[level] = c;
        Some(list[c]).filter(|id| exists(*id))
    }
}

/// One frame of `World_Update`'s level loop (0x0064B010), pulled a creature at a time: levels 4 to 0, each from its t0
/// with its budget less the carry; before each creature the clock is read and the creature taken if it is the level's
/// first, the mode is the loading one, or `now - t0 <= budget`; the level ends where `NextObject` gives none or the
/// first creature again; at its end the overrun against its full budget is added to the carry.
#[derive(Clone, Debug)]
pub(super) struct Walk {
    /// The level being walked; [`LEVELS`] before the first.
    pub(super) level: usize,
    t0: i64,
    budget: i64,
    carry: i64,
    first_obj: Option<u32>,
    /// Only the unlimited loading pass needs a fallback if its first object leaves the list.
    loading_seen: Option<std::collections::HashSet<u32>>,
    done: bool,
}

impl Walk {
    pub(super) fn new(loading: bool) -> Self {
        Self {
            level: LEVELS,
            t0: 0,
            budget: 0,
            carry: 0,
            first_obj: None,
            loading_seen: loading.then(Default::default),
            done: false,
        }
    }

    /// 0x0064B07A-0x0064B0A4: the level's t0, and its budget, the table's less the carry, 0 at most.
    fn open(&mut self, level: usize, clock: &mut dyn FnMut() -> i64) {
        self.level = level;
        self.t0 = clock();
        self.budget = (LEVEL_BUDGET_US[level] - self.carry).max(0);
        self.first_obj = None;
        if let Some(seen) = &mut self.loading_seen {
            seen.clear();
        }
    }

    /// The native stop at the first object (0x0064B141) survives ordinary list changes, including an object
    /// rejoining at the tail. During loading there is no clock limit. If an update removed the first object,
    /// the cursor can cycle forever. In that case only, skip repeats and finish when one full turn of the
    /// current list finds no unseen object. An erase can shift an unvisited object behind the cursor.
    fn next_on_level(&mut self, slice: &mut AiSlice, list: &[u32], exists: &dyn Fn(u32) -> bool) -> Option<u32> {
        let id = slice.next_object(self.level, list, exists)?; // CALL 0x0064B0FB
        if self.first_obj == Some(id) {
            return None;
        }
        let first = self.first_obj.get_or_insert(id);
        if let Some(seen) = &mut self.loading_seen
            && !seen.insert(id)
            && !list.contains(first)
        {
            for _ in 1..list.len() {
                let next = slice.next_object(self.level, list, exists)?;
                if seen.insert(next) {
                    return Some(next);
                }
            }
            return None;
        }
        Some(id)
    }

    /// The next creature the pass takes, or none at the frame's end. `opened` is told of each level as it is opened
    /// (its number and budget), for the profile.
    pub(super) fn next(
        &mut self,
        slice: &mut AiSlice,
        lists: &[Vec<u32>; LEVELS],
        clock: &mut dyn FnMut() -> i64,
        exists: &dyn Fn(u32) -> bool,
        opened: &mut dyn FnMut(usize, i64),
    ) -> Option<u32> {
        if self.done {
            return None;
        }
        if self.level == LEVELS {
            self.open(LEVELS - 1, clock);
            opened(LEVELS - 1, self.budget);
        }
        loop {
            let level = self.level;
            // 0x0064B0C0: the clock before the creature; the first, or the loading mode, runs whatever it reads.
            if (self.first_obj.is_none() || self.loading_seen.is_some() || clock() - self.t0 <= self.budget)
                && let Some(id) = self.next_on_level(slice, &lists[level], exists)
            {
                return Some(id);
            }
            // The level's end: the overrun is counted against its own budget, not the reduced one (0x0064B0F8).
            self.carry += (clock() - self.t0 - LEVEL_BUDGET_US[level]).max(0);
            if level == 0 {
                self.done = true;
                return None;
            }
            self.open(level - 1, clock);
            opened(level - 1, self.budget);
        }
    }
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
