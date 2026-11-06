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
//! What the pass runs is `CCCreature::Update` (0x006BE4B0, slot 87 at +0x15c; the call at +0x64 after it is a no-op for a
//! creature): the idle twitch and ambient timers, the effects' ageing, corpse decay, perception, the threat table, the
//! approach timer, the roam check, regeneration, the melee rings' refresh, the party's update, the heartbeat, and last
//! `StepCommands` (the commands, their sub-actions, the abilities). It is given the creature's `ObjectTimer` +8
//! (`ObjectTimer::Update` 0x006FA1D0, read at 0x006BE58D): the world-clock milliseconds since the creature's own last update,
//! so a creature that skipped frames is handed all of them at its turn ([`begin_frame`], [`crate::world::World::update_ms`]).
//!
//! What does not wait for the pass is `ClientAIMaster::Update` (0x0064A2D0), a loop over every object, unfiltered, each frame
//! with the frame's own `ObjectTimer`: `UpdateFade`, and slot 0x160 (`CCCreature::RefreshIsInParty` 0x006BD4D0), which runs
//! `UpdateMovement` (slot 0x110, 0x006BB890: the blocked count, the movement controller, the creature's placing), the
//! movement sounds, animation events, body tilt, look-at, the cooldowns' tick, the melee rings' centres, the quickbar and the
//! selection ring; then the `VfxManager` and the animation manager. That function has a throttle of its own
//! (`ThrottleUpdate` 0x006A5200, dt accumulated in +0xD00): a creature that is not in the party, whose model is not flagged
//! (+0xCFC clear) and with the global byte 0x00C021C0 set runs it only once 0.1 s, 0.2 s or 0.5 s of dt (0x00B0F290,
//! 0x00B0F294, 0x00B0F28C, by the model holder's slot 0x64) has gathered. The host takes every creature as flagged (see
//! `approach::fighting`), so it runs every frame.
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

/// What an update costs a creature with nothing to do: no command current or queued, not in combat. The update then runs
/// its timers and returns through the cheap branches (the throttled perception, no threat, an empty command step).
/// INFERRED, like [`UPDATE_COST_US`]: the exe's time is real, and an area holds dozens of idle creatures in the level-1
/// list against the few that fight; at 50 us each they would fill the 192 us budget with four, and a pack wolf's path
/// search was called once in 16 frames (paragon-agent-2's recording, #429). The rule that carries over is that an idle
/// creature is an order of magnitude cheaper than a busy one; the figure is the one to change when the exe's updates
/// are measured.
pub const IDLE_UPDATE_COST_US: i64 = 4;

/// A creature's update cost for the pass: nothing for an object whose active byte (+0x2C5) is clear (the pass steps over
/// it), [`IDLE_UPDATE_COST_US`] for a creature with nothing to do, [`UPDATE_COST_US`] for a busy one.
pub fn update_cost(world: &crate::world::World, id: u32) -> i64 {
    let Some(o) = world.get(id).filter(|o| o.active) else {
        return 0;
    };
    let busy = o.current.is_some() || !o.commands.is_empty() || o.state.get("combat_state").copied().unwrap_or(0) != 0;
    if busy { UPDATE_COST_US } else { IDLE_UPDATE_COST_US }
}

/// What the world keeps of the time slice between frames: the AIMaster's level lists in the order the creatures joined them,
/// the cursors, which creatures the last pass updated, and each creature's `ObjectTimer`.
///
/// Not yet run (`due` is `None`: a headless world, a test) every creature updates, with the frame's time.
#[derive(Clone, Debug, Default)]
pub struct SliceState {
    slice: AiSlice,
    /// `AIMaster` +0x14 x level: the creatures of each level, appended as they join (`LevelList::AddUnique` 0x0064B2B0 is
    /// a `push_back`; `Remove` 0x0064B210 erases, keeping the order of the rest).
    lists: [Vec<u32>; 5],
    due: Option<std::collections::HashSet<u32>>,
    /// The `ObjectTimer` (`CCObject` +0x2B8) of each listed creature: the milliseconds of the world clock since its last
    /// update, not yet taken by one. A creature absent here has not had its first update (see [`begin_frame`]).
    pending_ms: std::collections::HashMap<u32, f32>,
    /// `ObjectTimer` +8 of the creatures updated this frame: the milliseconds since each one's last update.
    dt_ms: std::collections::HashMap<u32, f32>,
}

impl SliceState {
    /// Whether the creature's update runs this frame (a pass has been made and chose it, or none has been made).
    pub fn due(&self, id: u32) -> bool {
        self.due.as_ref().is_none_or(|d| d.contains(&id))
    }

    /// The milliseconds a creature's update this frame is given: its `ObjectTimer`'s +8, the time since its last update
    /// (0 for a creature not updated this frame). `frame_ms` is what a world with no pass gives: the frame's.
    pub fn update_ms(&self, id: u32, frame_ms: f32) -> f32 {
        match self.due {
            None => frame_ms,
            Some(_) => self.dt_ms.get(&id).copied().unwrap_or(0.0),
        }
    }

    /// [`SliceState::update_ms`] in seconds, exact when no pass has been made.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        match self.due {
            None => frame_secs,
            Some(_) => self.dt_ms.get(&id).copied().unwrap_or(0.0) * 0.001,
        }
    }

    /// The creatures of a level, in list order (for tests and traces).
    pub fn list(&self, level: usize) -> &[u32] {
        &self.lists[level]
    }
}

/// Keeps the level lists as `AIMaster::SetAILevel` (0x0064B400) and `ClearAILevel` (0x0064B240) do: a creature that left a
/// level is erased from its list, one that joined is appended (several in one frame in id order: the order they joined in
/// within a frame is not kept).
fn sync_lists(world: &crate::world::World, state: &mut SliceState) {
    let mut at: [Vec<u32>; 5] = Default::default();
    let mut ids = world.ids();
    ids.sort_unstable();
    for id in ids {
        if world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::ObjectType::Creature)
            && let Ok(level) = usize::try_from(crate::party::ai_level(world, id))
            && level < 5
        {
            at[level].push(id);
        }
    }
    for (level, now) in at.iter().enumerate() {
        let set: std::collections::HashSet<u32> = now.iter().copied().collect();
        state.lists[level].retain(|id| set.contains(id));
        let kept: std::collections::HashSet<u32> = state.lists[level].iter().copied().collect();
        state.lists[level].extend(now.iter().copied().filter(|id| !kept.contains(id)));
    }
}

/// One frame of `World_Update` (0x0064B010): the pass chooses the creatures whose update runs (`frame_ms` is the frame's
/// milliseconds on the world clock; `loading` the game mode 9, where every creature updates once), and each one's
/// `ObjectTimer` (`ObjectTimer::Update` 0x006FA1D0, which `CCCreature::Update` runs at 0x006BE58D) is read: the world-clock
/// time since its last update, so a creature that skipped frames gets all of them at its next. A creature's first update
/// finds the timer unset and only sets it: it is given 0 ms (0x006FA1D0's first branch writes +0 and +4, not +8).
///
/// Not run for a frame the world does not update (held, paused, or a mode without the world pass): the clock stands, and
/// `update_held` already says no creature updates.
pub fn begin_frame(world: &mut crate::world::World, frame_ms: f32, loading: bool) {
    let mut state = std::mem::take(&mut world.slice);
    state.dt_ms.clear();
    if world.world_held() || !world.interface.game_mode.runs_world() || world.paused() {
        state.due = Some(Default::default());
        world.slice = state;
        return;
    }
    sync_lists(world, &mut state);
    let lists = state.lists.clone();
    let ran = state.slice.pass(&lists, |o| update_cost(world, o), loading);
    let due: std::collections::HashSet<u32> = ran.into_iter().collect();
    let listed: std::collections::HashSet<u32> = lists.iter().flatten().copied().collect();
    state.pending_ms.retain(|id, _| listed.contains(id));
    for id in listed {
        if due.contains(&id) {
            let dt = state.pending_ms.get(&id).map_or(0.0, |p| p + frame_ms);
            state.pending_ms.insert(id, 0.0);
            state.dt_ms.insert(id, dt);
        } else if let Some(p) = state.pending_ms.get_mut(&id) {
            *p += frame_ms;
        }
    }
    state.due = Some(due);
    world.slice = state;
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

    fn creatures(w: &mut crate::world::World, level: i32, n: usize) -> Vec<u32> {
        let area = w.get(w.hero()).unwrap().area;
        (0..n)
            .map(|i| {
                let id = w.add(
                    crate::world::ObjectType::Creature,
                    &format!("c{level}_{i}"),
                    "",
                    area,
                    [0.0; 3],
                );
                let o = w.get_mut(id).unwrap();
                o.active = true;
                o.state.insert("ai_level", level);
                // Busy (in combat): the cost is the full one.
                o.state.insert("combat_state", 1);
                id
            })
            .collect()
    }

    #[test]
    fn a_world_with_no_pass_updates_everyone_with_the_frames_time() {
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 9);
        assert!(ids.iter().all(|i| !w.update_skipped(*i)));
        assert_eq!(w.update_ms(ids[0], 16.0), 16.0);
    }

    #[test]
    fn a_creature_that_skipped_frames_is_given_them_all_at_its_turn() {
        // 0x006FA1D0: the ObjectTimer is the world time since the creature's last update; the first update only sets it.
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 9);
        let mut last: std::collections::HashMap<u32, usize> = Default::default();
        let mut skipped = 0;
        for frame in 0..30 {
            begin_frame(&mut w, 16.0, false);
            for id in &ids {
                if w.update_skipped(*id) {
                    assert_eq!(w.update_ms(*id, 16.0), 0.0, "a skipped creature is given nothing");
                    skipped += 1;
                    continue;
                }
                let dt = w.update_ms(*id, 16.0);
                match last.insert(*id, frame) {
                    None => assert_eq!(dt, 0.0, "the first update only sets the timer"),
                    Some(before) => assert_eq!(dt, 16.0 * (frame - before) as f32, "frame {frame}"),
                }
            }
        }
        assert!(
            skipped > 0,
            "nine creatures do not fit one frame's 192 us at 50 us each"
        );
        assert!(last.len() == 9);
    }

    #[test]
    fn the_first_creature_of_a_level_updates_every_frame_and_a_short_level_all() {
        let mut w = crate::world::World::default();
        let few = creatures(&mut w, 2, 3);
        for _ in 0..4 {
            begin_frame(&mut w, 16.0, false);
            assert!(few.iter().all(|i| !w.update_skipped(*i)));
        }
    }

    #[test]
    fn lists_keep_the_order_the_creatures_joined() {
        let mut w = crate::world::World::default();
        let a = creatures(&mut w, 1, 2);
        begin_frame(&mut w, 16.0, false);
        assert_eq!(w.slice.list(1), a.as_slice());
        // One leaves the level and a new one joins: the list keeps the order of the rest and appends the newcomer.
        w.get_mut(a[0]).unwrap().state.insert("ai_level", 2);
        let b = creatures(&mut w, 1, 1);
        begin_frame(&mut w, 16.0, false);
        assert_eq!(w.slice.list(1), &[a[1], b[0]]);
        assert_eq!(w.slice.list(2), &[a[0]]);
    }

    #[test]
    fn a_held_world_updates_no_creature_and_keeps_the_time() {
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 2);
        begin_frame(&mut w, 16.0, false);
        begin_frame(&mut w, 16.0, false);
        w.set_paused(true);
        begin_frame(&mut w, 16.0, false);
        assert!(ids.iter().all(|i| w.update_skipped(*i)));
        w.set_paused(false);
        begin_frame(&mut w, 16.0, false);
        // The held frame took no time: the next update is given the one frame since the last.
        assert!(ids.iter().all(|i| w.update_ms(*i, 16.0) == 16.0));
    }

    #[test]
    fn the_updates_own_timers_count_the_time_since_its_last_update() {
        // The heartbeat (0x006BE889) adds the update's seconds: a creature sliced out of frames loses none of them.
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 9);
        for id in &ids {
            w.get_mut(*id).unwrap().creature.heartbeat = Some(1000.0);
        }
        let mut first: std::collections::HashMap<u32, usize> = Default::default();
        let mut last: std::collections::HashMap<u32, usize> = Default::default();
        for frame in 0..30 {
            begin_frame(&mut w, 16.0, false);
            crate::raise_update_events(&mut w, 16.0);
            for id in &ids {
                if !w.update_skipped(*id) {
                    first.entry(*id).or_insert(frame);
                    last.insert(*id, frame);
                }
            }
        }
        for id in &ids {
            let spent = w.get(*id).unwrap().creature.timers.heartbeat_s;
            let want = 0.016 * (last[id] - first[id]) as f32;
            assert!((spent - want).abs() < 1e-3, "{id}: {spent} against {want}");
        }
    }

    #[test]
    fn idle_creatures_in_a_crowded_level_do_not_starve_a_busy_one() {
        // Sixty idle creatures and one wolf with a command in level 1: the wolf is reached every other frame at worst.
        let mut w = crate::world::World::default();
        let idle = creatures(&mut w, 1, 60);
        for id in &idle {
            w.get_mut(*id).unwrap().state.insert("combat_state", 0);
        }
        let wolf = creatures(&mut w, 1, 1)[0];
        assert_eq!(update_cost(&w, wolf), UPDATE_COST_US);
        assert_eq!(update_cost(&w, idle[0]), IDLE_UPDATE_COST_US);
        let mut gaps = Vec::new();
        let mut last = None;
        for frame in 0..60 {
            begin_frame(&mut w, 50.0, false);
            if !w.update_skipped(wolf) {
                if let Some(l) = last {
                    gaps.push(frame - l);
                }
                last = Some(frame);
            }
        }
        assert!(gaps.iter().all(|g| *g <= 2), "{gaps:?}");
    }
}
