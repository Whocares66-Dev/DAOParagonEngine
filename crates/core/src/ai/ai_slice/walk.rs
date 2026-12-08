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
    first: bool,
    first_obj: Option<u32>,
    loading: bool,
    done: bool,
}

impl Walk {
    pub(super) fn new(loading: bool) -> Self {
        Self {
            level: LEVELS,
            t0: 0,
            budget: 0,
            carry: 0,
            first: true,
            first_obj: None,
            loading,
            done: false,
        }
    }

    /// 0x0064B07A-0x0064B0A4: the level's t0, and its budget, the table's less the carry, 0 at most.
    fn open(&mut self, level: usize, clock: &mut dyn FnMut() -> i64) {
        self.level = level;
        self.t0 = clock();
        self.budget = (LEVEL_BUDGET_US[level] - self.carry).max(0);
        self.first = true;
        self.first_obj = None;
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
            if self.first || self.loading || clock() - self.t0 <= self.budget {
                let o = slice.next_object(level, &lists[level], exists); // CALL 0x0064B0FB
                let wrapped = o.is_some() && o == self.first_obj && !self.first;
                if self.first {
                    self.first_obj = o;
                }
                self.first = false;
                if let Some(o) = o.filter(|_| !wrapped) {
                    return Some(o);
                }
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
