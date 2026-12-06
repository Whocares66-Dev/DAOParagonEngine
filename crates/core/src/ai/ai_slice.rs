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
//! selection ring; then the `VfxManager` and the animation manager. That function has a throttle of its own, [`crate::game::creature_throttle`]
//! (`ThrottleUpdate` 0x006A5200, dt accumulated in +0xD00): a creature that is not in the party and whose model is not flagged
//! (+0xCFC clear) runs it only once 0.1 s, 0.2 s or 0.5 s of dt (by the model holder's level of detail) has gathered, and is then
//! given all of it; the global byte 0x00C021C0 that enables it is 1 and nothing writes it. The host gates its movement, tilt and
//! look-at systems per creature by it (creature/update_gate.rs).
//!
//! The clock is real. `Clock::Microseconds` (0x004BFFF0) is `EngineServices::GetMicroseconds` (0x004BFF40):
//! `QueryPerformanceCounter` scaled by 1,000,000 over the frequency, as 64-bit microseconds (0 if the call fails). Per level
//! the pass reads it once at the level's start (t0), once before each creature it considers (taken only if it is the level's
//! first, or the loading mode, or `now - t0 <= budget`, so the creature about to run is not counted), and once at the
//! level's end, where `elapsed - budget(level)` (the level's full budget, not the reduced one), if not negative, is added
//! to the overrun carried to the levels after it (0x0064B0F8-0x0064B12A). The budget of a level is its table entry less the
//! carry, 0 when that is negative or zero. The creature's work between two reads is slots 0x15c and 0x64 of its vtable.
//!
//! The pass is measured as the exe measures it: the host pulls the creatures one at a time ([`next_creature`]) and runs each
//! one's whole update (`crate::world_update`, then the host's command step) before asking for the next, so the clock read
//! before each creature has the updates before it in it. The rule itself is a walk over the lists against an injected clock
//! ([`AiSlice::pass`] for a test's own costs); the world's clock is [`SliceState::now_us`], the real one or a test's
//! ([`SliceState::set_clock`]).
//!
//! What the exe does once a frame outside the spans, before the pass: `AIMaster::Update` (0x0064AF00, the events' delivery,
//! so the scripts they run) and `CCArea::RebuildCreatureTree` (0x00686C10, perception's tree); after it,
//! `CCModule::UpdateAreaList` (0x005FE200). Inside a creature's span, besides slots 0x15c and 0x64: `NextObject`'s lookup and
//! the AIMaster's script context reset (0x0064B10D-0x0064B135), a few stores. `PARAGON_SLICE_PROFILE` makes the pass keep a
//! [`FrameReport`] ([`SliceState::set_profiling`]).

/// The whole milliseconds of a time in seconds, as `CCCreature::UpdateMovement` (0x006BB890) makes the client update's: the
/// double 1000.0 at 0x00AEBC00, multiplied at 0x006BB8B3 (the product a double's, not rounded to a float), then `ftol` at
/// 0x006BB8B9 (truncated toward zero).
pub fn ms_of(secs: f32) -> f32 {
    (f64::from(secs) * f64::from(MS_PER_SECOND)).trunc() as f32
}

/// The double 1000.0 at 0x00AEBC00 (`CCCreature::UpdateMovement` 0x006BB890, at 0x006BB8B3).
pub const MS_PER_SECOND: f32 = 1000.0;

/// The double at 0x00AE7118, by which the engine makes seconds of milliseconds: its bytes are 0x3F50624DE0000000, the
/// float 0.001 widened (0.0010000000474974513), not the double nearest 0.001, so some whole milliseconds round to the
/// float above the one 0.001 would give (5 ms is 0x3BA3D70B).
pub(crate) const SECONDS_PER_MS: f64 = 0.001_f32 as f64;

/// The seconds of an update's milliseconds as `CCCreature::Update` (0x006BE4B0) makes them at 0x006BE5A1-0x006BE5BE (`FILD`
/// the ms, `FSTP float`, `FMUL double [0x00AE7118]`, `FSTP float`), and `UpdateThreatTable` (0x006AB620) at 0x006AB6A3: the
/// milliseconds as a float, times the double 0.001, rounded to a float. The heartbeat and the party's update take these.
pub fn secs_of_ms(ms: f32) -> f32 {
    (f64::from(ms) * SECONDS_PER_MS) as f32
}

/// The budget of each level in microseconds, level 0 first (0x00B06AFC to 0x00B06B0C).
pub const LEVEL_BUDGET_US: [i64; 5] = [128, 192, 480, 1200, 3000];

/// The number of AI levels: the budget table's entries (0x00B06AFC to 0x00B06B0C), the pass starting at the last.
const LEVELS: usize = LEVEL_BUDGET_US.len();

/// The lists' cursors (`LevelList` +0x10), kept between frames.
#[derive(Clone, Debug, Default)]
pub struct AiSlice {
    cursors: [usize; 5],
}

impl AiSlice {
    /// `LevelList::NextObject` (0x0064AC10): the cursor steps on and is kept where it is below the list's length, else it goes
    /// back to 0 (0x0064AC2C: a compare, not a remainder, so a cursor left past a list that has since shrunk restarts at the
    /// first); gives the creature there, or none where `exists` finds no object for the id (`GetGameObjectById` null at
    /// 0x0064AC5D: the function returns 0 and the level's pass ends).
    fn next_object(&mut self, level: usize, list: &[u32], exists: &dyn Fn(u32) -> bool) -> Option<u32> {
        if list.is_empty() {
            return None;
        }
        let stepped = self.cursors[level] + 1;
        let c = if stepped < list.len() { stepped } else { 0 };
        self.cursors[level] = c;
        Some(list[c]).filter(|id| exists(*id))
    }

    /// One frame's pass against a test's clock: the creatures it runs, in its order. `run` does a creature's update (and
    /// moves the clock by its cost); `loading` is the loading game mode, where every creature updates once.
    pub fn pass(
        &mut self,
        lists: &[Vec<u32>; 5],
        clock: &mut dyn FnMut() -> i64,
        run: &mut dyn FnMut(u32),
        loading: bool,
    ) -> Vec<u32> {
        let mut walk = Walk::new(loading);
        let mut ran = Vec::new();
        while let Some(o) = walk.next(self, lists, clock, &|_| true, &mut |_, _| {}) {
            ran.push(o);
            run(o);
        }
        ran
    }
}

/// One frame of `World_Update`'s level loop (0x0064B010), pulled a creature at a time: levels 4 to 0, each from its t0 with
/// its budget less the carry; before each creature the clock is read and the creature taken if it is the level's first, the
/// mode is the loading one, or `now - t0 <= budget`; the level ends where `NextObject` gives none or the first creature again;
/// at its end the overrun against its full budget is added to the carry.
#[derive(Clone, Debug)]
struct Walk {
    /// The level being walked; [`LEVELS`] before the first.
    level: usize,
    t0: i64,
    budget: i64,
    carry: i64,
    first: bool,
    first_obj: Option<u32>,
    loading: bool,
    done: bool,
}

impl Walk {
    fn new(loading: bool) -> Walk {
        Walk {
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

    /// The next creature the pass takes, or none at the frame's end. `opened` is told of each level as it is opened (its
    /// number and budget), for the profile.
    fn next(
        &mut self,
        slice: &mut AiSlice,
        lists: &[Vec<u32>; 5],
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

/// Times named parts of a creature's update for the profile (a route search), with the slice's clock.
#[derive(Clone)]
struct Meter(std::sync::Arc<MeterInner>);

struct MeterInner {
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    /// The profile's named parts of the updates ([`SliceState::time_part`]), kept only while profiling.
    profiling: std::sync::atomic::AtomicBool,
    parts: std::sync::Mutex<std::collections::HashMap<(u32, &'static str), i64>>,
}

/// `std::time::Instant` in microseconds since the first reading: a high-resolution monotonic clock, as
/// `QueryPerformanceCounter` is.
fn real_clock() -> i64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    i64::try_from(EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros()).unwrap_or(i64::MAX)
}

impl Meter {
    fn new(clock: impl Fn() -> i64 + Send + Sync + 'static) -> Meter {
        Meter(std::sync::Arc::new(MeterInner {
            clock: Box::new(clock),
            profiling: Default::default(),
            parts: Default::default(),
        }))
    }
    fn take_parts(&self) -> std::collections::HashMap<(u32, &'static str), i64> {
        std::mem::take(&mut *self.0.parts.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn profiling(&self) -> bool {
        self.0.profiling.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Default for Meter {
    fn default() -> Meter {
        Meter::new(real_clock)
    }
}

impl std::fmt::Debug for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Meter")
    }
}

/// A named part of a creature's update timed for the profile alone ([`SliceState::time_part`]).
#[must_use = "the time is taken when the guard is dropped"]
pub struct TimedPart {
    meter: Meter,
    key: (u32, &'static str),
    start: i64,
}

impl Drop for TimedPart {
    fn drop(&mut self) {
        let spent = ((self.meter.0.clock)() - self.start).max(0);
        *self
            .meter
            .0
            .parts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(self.key)
            .or_insert(0) += spent;
    }
}

/// One level of a frame's pass, for the profile ([`SliceState::report`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelReport {
    /// The creatures in the level's list.
    pub listed: usize,
    /// How many of them the pass reached (updated) this frame.
    pub reached: usize,
    /// The level's budget this frame: its table entry less the overruns carried from the levels before it, 0 at least.
    pub budget_us: i64,
    /// The microseconds the creatures it ran took, as measured between them.
    pub charged_us: i64,
}

/// One creature of a frame's pass, for the profile.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureReport {
    pub id: u32,
    pub level: usize,
    /// Whether the pass reached it this frame.
    pub reached: bool,
    /// What its update took this frame, measured (0 when not reached).
    pub charge_us: i64,
    /// The named parts of that update ([`SliceState::time_part`]), microseconds each.
    pub parts: Vec<(&'static str, i64)>,
}

/// A frame's pass, for the profile (`PARAGON_SLICE_PROFILE`): per level, then per listed creature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameReport {
    /// Level 0 first.
    pub levels: [LevelReport; 5],
    pub creatures: Vec<CreatureReport>,
}

/// What the world keeps of the time slice between frames: the AIMaster's level lists in the order the creatures joined them,
/// the cursors, the pass under way, which creatures it has run, and each creature's `ObjectTimer`.
///
/// Not yet run (`due` is `None`: a headless world, a test) every creature updates, with the frame's time.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct SliceState {
    slice: AiSlice,
    /// `AIMaster` +0x14 x level: the creatures of each level, appended as they join (`LevelList::AddUnique` 0x0064B2B0 is
    /// a `push_back`; `Remove` 0x0064B210 erases, keeping the order of the rest).
    lists: [Vec<u32>; 5],
    /// The creatures the pass has taken this frame so far (the one whose turn it is among them).
    due: Option<std::collections::HashSet<u32>>,
    /// This frame's walk of the levels, while the pass is under way.
    walk: Option<Walk>,
    /// The creature whose update is running and the clock as it began, for the profile's charge.
    running: Option<(u32, usize, i64)>,
    /// The world clock in milliseconds as the frames have moved it ([`begin_frame`]'s `frame_ms` summed): `EC::WorldTimer`'s
    /// reading, whole milliseconds of which `ObjectTimer::Update` (0x006FA1D0) takes.
    clock_ms: f64,
    /// The `ObjectTimer` (`CCObject` +0x2B8) of each creature: the world clock at its last `ObjectTimer::Update`. A creature
    /// absent here has not had its first update (see [`next_creature`]).
    last_ms: std::collections::HashMap<u32, f64>,
    /// `ObjectTimer` +8 of the creatures updated this frame: the milliseconds since each one's last update.
    dt_ms: std::collections::HashMap<u32, f32>,
    /// The profile's named parts and the slice's clock.
    meter: Meter,
    /// The creatures whose byte +0xCFC is set (`CCCreature::UpdateByte0xCFC` 0x006A42E0), as the host last made them
    /// ([`SliceState::set_flagged`]); `None` before it has (a headless world, a test): every creature is taken as flagged.
    flagged: Option<std::collections::HashSet<u32>>,
    /// The pass's profile, made only while profiling ([`SliceState::set_profiling`]).
    report: Option<FrameReport>,
    /// The creatures the pass has run this frame, in the order it ran them: level 4 to 0, each level round-robin from its
    /// cursor (`World_Update` 0x0064B010).
    order: Vec<u32>,
    /// This frame's client pass (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160 behind `ThrottleUpdate` 0x006A5200), as the
    /// host's gate made it ([`SliceState::set_client_pass`]): the seconds each creature's slot 0x160 runs with, `None` for a
    /// throttled or unlisted one. A creature the host has no gate for runs with the frame's time while listed. `None` before
    /// the host has said (a headless world, a test).
    client: Option<std::collections::HashMap<u32, Option<f32>>>,
}

impl crate::world::World {
    /// The AIMaster's time slice ([`SliceState`]), a resource of the rules' world: which creatures the world pass
    /// updates this frame and the time each is given.
    pub fn slice(&self) -> &SliceState {
        self.ecs().resource::<SliceState>()
    }

    /// [`Self::slice`], to change it.
    pub fn slice_mut(&mut self) -> &mut SliceState {
        self.ecs_mut().resource_mut::<SliceState>().into_inner()
    }
}

impl SliceState {
    /// Times a named part of a creature's update for the profile alone (a route search inside the command step): nothing
    /// unless profiling.
    pub fn time_part(&self, id: u32, part: &'static str) -> Option<TimedPart> {
        self.meter.profiling().then(|| TimedPart {
            meter: self.meter.clone(),
            key: (id, part),
            start: (self.meter.0.clock)(),
        })
    }

    /// Makes the pass keep a [`FrameReport`], and the named parts be timed.
    pub fn set_profiling(&mut self, on: bool) {
        self.meter.0.profiling.store(on, std::sync::atomic::Ordering::Relaxed);
        if !on {
            self.report = None;
        }
    }

    /// The pass's profile, while profiling (none for a frame the world did not update). Whole once the pass has ended.
    pub fn report(&self) -> Option<&FrameReport> {
        self.report.as_ref()
    }

    /// Gives the slice another clock (microseconds, monotonic): for tests.
    pub fn set_clock(&mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) {
        let profiling = self.meter.profiling();
        self.meter = Meter::new(clock);
        self.set_profiling(profiling);
    }

    /// Whether the creature's update has run or is running this frame (the pass has taken it, or no pass has been made).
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

    /// `ObjectTimer::Update` (0x006FA1D0) out of the creature's own update, as `Conversation::ReleaseLookAt` (0x007F2800)
    /// calls it at 0x007F2B0B on the creature's timer (+0x2B8): the timer is set to the world clock now (its first branch sets
    /// it the same way), so the creature's next update counts from here and is not handed the time it was held. That next
    /// update calls `ObjectTimer::Update` itself (0x006BE58D), which writes +8 again, and only then loads +8 (0x006BE59A):
    /// the value written here is overwritten first, so this frame's grant is left as it is.
    ///
    /// Answers what it writes to +8, the whole milliseconds since the timer was last set (`SubtractTimes` 0x00A35ED0 at
    /// 0x006FA240), which the creature's update out of the pass reads (0x006BE59A, [`crate::world_update::update_out_of_turn`](crate::frame::update_out_of_turn));
    /// 0 for a timer not yet set, whose first branch writes no +8 (0x006FA211). Only the milliseconds of `SubtractTimes`'
    /// (day, ms) difference are kept (+8 takes its `outMs` alone, 0x006FA252): whole world-timer days ([`crate::world::state::timer::DAY_MS`])
    /// apart drop out, as [`crate::world::state::timer::ObjectTimer::update`] has them. The world clock here never runs back, so its
    /// earlier-time answer (-2) is not reached.
    pub fn object_timer_update(&mut self, id: u32) -> f32 {
        let now = self.clock_ms;
        let dt = self.last_ms.get(&id).map_or(0.0, |last| {
            (now.floor() - last.floor()).rem_euclid(crate::world::state::timer::DAY_MS as f64) as f32
        });
        self.last_ms.insert(id, now);
        dt
    }

    /// A creature's update run out of the pass's order ([`crate::frame::UpdateRun::owed`]) is given `ms`, what its
    /// `ObjectTimer` read where the update was called: due, with that time, until [`SliceState::end_out_of_turn`].
    pub(crate) fn begin_out_of_turn(&mut self, id: u32, ms: f32) {
        self.due.get_or_insert_with(Default::default).insert(id);
        self.dt_ms.insert(id, ms);
    }

    /// The update out of the pass's order is over: the creature is as the pass has it, not yet taken this frame (the owed
    /// updates run before the levels' walk).
    pub(crate) fn end_out_of_turn(&mut self, id: u32) {
        if let Some(due) = self.due.as_mut() {
            due.remove(&id);
        }
        self.dt_ms.remove(&id);
    }

    /// [`SliceState::update_ms`] in seconds ([`secs_of_ms`]), the frame's when no pass has been made.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        match self.due {
            None => frame_secs,
            Some(_) => secs_of_ms(self.dt_ms.get(&id).copied().unwrap_or(0.0)),
        }
    }

    /// The host's answer for `UpdateByte0xCFC` this frame: the creatures whose model is flagged (`crate::game::creature_throttle::flagged`).
    pub fn set_flagged(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.flagged = Some(ids.into_iter().collect());
    }

    /// The creature's byte +0xCFC. The throttle ([`crate::game::creature_throttle`]) and the approach's standing limit
    /// (`approach::fighting`) read it. Before the host has said, set.
    pub fn is_flagged(&self, id: u32) -> bool {
        self.flagged.as_ref().is_none_or(|f| f.contains(&id))
    }

    /// The creatures of a level, in list order (for tests and traces).
    pub fn list(&self, level: usize) -> &[u32] {
        &self.lists[level]
    }

    /// The creatures the pass has run this frame, in its order.
    pub fn order(&self) -> &[u32] {
        &self.order
    }

    /// The host's client pass of this frame: each gated creature's slot-0x160 seconds, `None` where throttled or unlisted.
    pub fn set_client_pass(&mut self, pass: impl IntoIterator<Item = (u32, Option<f32>)>) {
        self.client = Some(pass.into_iter().collect());
    }

    /// The seconds the creature's slot 0x160 runs with this frame, if it runs: the host's answer, else the frame's for a
    /// `listed` creature (none for an unlisted one, `ClientAIMaster` walking only its list).
    pub fn client_secs(&self, id: u32, listed: bool, frame_secs: f32) -> Option<f32> {
        match self.client.as_ref().and_then(|c| c.get(&id)) {
            Some(dt) => *dt,
            None => listed.then_some(frame_secs),
        }
    }

    /// The microseconds of the slice's clock (`Clock::Microseconds` 0x004BFFF0): the real clock, or a test's.
    pub fn now_us(&self) -> i64 {
        (self.meter.0.clock)()
    }

    /// Whether a pass has been made: the host runs the world's frame (a headless world, a test, has none).
    pub fn has_pass(&self) -> bool {
        self.due.is_some()
    }

    /// An object's level changed (`AIMaster::SetAILevel` 0x0064B400): erased from the list of `from` (`LevelList::Remove`
    /// 0x0064B210: `VectorRemoveValue`, the rest keeping their order, the cursor +0x10 not moved) and appended to that of `to`
    /// (`LevelList::AddUnique` 0x0064B2B0: `push_back` where it is not already listed). A level outside 0..=4 is in no list.
    /// An object given another id (`World::rekey`): its place in its list is the new id's.
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for id in self.lists.iter_mut().flatten() {
            if *id == old {
                *id = new;
            }
        }
    }

    pub(crate) fn move_level(&mut self, id: u32, from: i32, to: i32) {
        if let Some(list) = usize::try_from(from).ok().and_then(|l| self.lists.get_mut(l)) {
            list.retain(|o| *o != id);
        }
        if let Some(list) = usize::try_from(to).ok().and_then(|l| self.lists.get_mut(l))
            && !list.contains(&id)
        {
            list.push(id);
        }
    }
}

/// The head of one frame of `World_Update` (0x0064B010): the pass opened over the level lists as they stand, which only
/// `AIMaster::SetAILevel` (0x0064B400) and `ClearAILevel` (0x0064B240) change ([`SliceState::move_level`]): a placeable, a
/// trigger and an area of effect join level 0 as they are made (`World::add`), a creature where its `UpdateAILevel` puts
/// it, an item only where a script sets its level, and each leaves its list in its destructor (`World::destroy`); `frame_ms`
/// is the frame's milliseconds on the world clock, `loading` the game mode 9, where every creature updates once. The host
/// then takes the creatures one at a time ([`next_creature`]) and runs each one's update whole before the next. False for a
/// frame the world does not update (held, paused, or a mode without the world pass): no creature is taken and the clock
/// stands.
///
/// The ObjectTimer is the world time since the creature's own last `ObjectTimer::Update`, so it keeps counting for a creature
/// the pass does not reach (sliced out, or at level -1) and for a conversation's participant, whose update returns before
/// its timer is read (0x006BE500-0x006BE51C, then 0x006BE58D): the first update after the conversation is given all of it.
/// An inactive creature's update returns before it too, but `CCObject::SetActive` (0x00698CD0) runs `ObjectTimer::Update`
/// on each change of the byte, so the timer's next reading counts from the reactivation: its inactive time is never handed
/// out (at the frame's grain: the reactivation's frame is given whole).
pub fn begin_frame(world: &mut crate::world::World, frame_ms: f32, loading: bool) -> bool {
    let mut state = std::mem::take(world.slice_mut());
    state.dt_ms.clear();
    state.order.clear();
    state.walk = None;
    state.running = None;
    state.report = None;
    state.due = Some(Default::default());
    if !world.world_runs() {
        *world.slice_mut() = state;
        return false;
    }
    state.clock_ms += f64::from(frame_ms);
    let now = state.clock_ms;
    state.last_ms.retain(|id, _| world.get(*id).is_some());
    for (id, last) in &mut state.last_ms {
        if !world.activity(*id).is_some_and(|o| o.active) {
            *last = now;
        }
    }
    if state.meter.profiling() {
        state.meter.take_parts();
        let mut report = FrameReport::default();
        for (level, list) in state.lists.iter().enumerate() {
            report.levels[level].listed = list.len();
        }
        state.report = Some(report);
    }
    state.walk = Some(Walk::new(loading));
    *world.slice_mut() = state;
    true
}

/// The next creature whose update runs this frame, in `World_Update`'s order, or none once the pass is over: the clock is
/// read before it, after the updates before it have run (0x0064B0C0), so the budget is measured. A creature whose active
/// byte (+0x2C5) is clear keeps its place in the round-robin and is passed by (0x0064B12F). Taking it is its update's start:
/// it is due from now on, and its `ObjectTimer` is read (0x006BE58D) unless it is a conversation's participant, whose
/// update returns before (the host's [`crate::game::creature_update`] gates then skip its parts). A creature's first update
/// finds the timer unset and only sets it: it is given 0 ms (0x006FA1D0's first branch writes +0 and +4, not +8).
pub fn next_creature(world: &mut crate::world::World) -> Option<u32> {
    let mut state = std::mem::take(world.slice_mut());
    let meter = state.meter.clone();
    let mut clock = || (meter.0.clock)();
    if let Some((id, level, start)) = state.running.take()
        && let Some(r) = state.report.as_mut()
    {
        let spent = (clock() - start).max(0);
        r.levels[level].reached += 1;
        r.levels[level].charged_us += spent;
        r.creatures.push(CreatureReport {
            id,
            level,
            reached: true,
            charge_us: spent,
            parts: Vec::new(),
        });
    }
    let mut taken = None;
    if let Some(mut walk) = state.walk.take() {
        let report = &mut state.report;
        let exists = |id: u32| world.get(id).is_some();
        while let Some(o) = walk.next(
            &mut state.slice,
            &state.lists,
            &mut clock,
            &exists,
            &mut |level, budget| {
                if let Some(r) = report.as_mut() {
                    r.levels[level].budget_us = budget;
                }
            },
        ) {
            if world.activity(o).is_some_and(|x| x.active) {
                taken = Some((o, walk.level));
                break;
            }
        }
        if taken.is_some() {
            state.walk = Some(walk);
        }
    }
    let Some((id, level)) = taken else {
        finish_report(&mut state);
        *world.slice_mut() = state;
        return None;
    };
    state.due.get_or_insert_with(Default::default).insert(id);
    state.order.push(id);
    if !world.is_frozen(id) {
        let dt = state.object_timer_update(id);
        state.dt_ms.insert(id, dt);
    }
    if state.report.is_some() {
        state.running = Some((id, level, clock()));
    }
    *world.slice_mut() = state;
    Some(id)
}

/// The profile's last lines once the pass is over: the listed creatures it did not reach, and the named parts.
fn finish_report(state: &mut SliceState) {
    let Some(r) = state.report.as_mut() else { return };
    let parts = state.meter.take_parts();
    for c in &mut r.creatures {
        let mut own: Vec<(&'static str, i64)> = parts
            .iter()
            .filter(|((o, _), _)| *o == c.id)
            .map(|((_, p), us)| (*p, *us))
            .collect();
        own.sort_unstable();
        c.parts = own;
    }
    for (level, list) in state.lists.iter().enumerate() {
        for id in list {
            if !r.creatures.iter().any(|c| c.id == *id) {
                r.creatures.push(CreatureReport {
                    id: *id,
                    level,
                    reached: false,
                    charge_us: 0,
                    parts: Vec::new(),
                });
            }
        }
    }
}

/// A whole frame's pass for a host that has nothing of its own between the creatures (a test, a tool): [`begin_frame`],
/// then each creature [`next_creature`] gives handed to `run`.
pub fn run_pass(
    world: &mut crate::world::World,
    frame_ms: f32,
    loading: bool,
    run: &mut dyn FnMut(&mut crate::world::World, u32),
) {
    if !begin_frame(world, frame_ms, loading) {
        return;
    }
    while let Some(id) = next_creature(world) {
        run(world, id);
    }
}

/// `EngineServices::GetMicroseconds` (0x004BFF40) from what the counter calls gave: the count times 1,000,000 over the
/// frequency, 0 where either call failed (`None`) or the frequency is 0.
pub fn get_microseconds(read: Option<(i64, i64)>) -> i64 {
    match read {
        Some((count, frequency)) if frequency != 0 => {
            (i128::from(count) * US_PER_SECOND / i128::from(frequency)) as i64
        }
        _ => 0,
    }
}

/// The microseconds in a second the counter is scaled by (0x004BFF40).
pub const US_PER_SECOND: i128 = 1_000_000;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// The engine shall make seconds of an update's milliseconds by the double at 0x00AE7118, which holds the float 0.001
    /// widened (bytes 0x3F50624DE0000000), the product rounded to a float once: 5 ms are the float 0x3BA3D70B, one above
    /// what the double nearest 0.001 gives, and 3 ms, a tie, round to even. [CCCreature::Update 0x006BE5A1-0x006BE5BE]
    #[test]
    fn an_updates_seconds_are_its_milliseconds_times_the_float_thousandth_widened() {
        assert_eq!(SECONDS_PER_MS.to_bits(), 0x3F50_624D_E000_0000);
        assert_eq!(secs_of_ms(5.0).to_bits(), 0x3BA3_D70B);
        assert_eq!(secs_of_ms(3.0).to_bits(), 0x3B44_9BA6);
        assert_eq!(secs_of_ms(1000.0), 1.0);
    }

    fn lists(level: usize, n: u32) -> [Vec<u32>; 5] {
        let mut l: [Vec<u32>; 5] = Default::default();
        l[level] = (1..=n).collect();
        l
    }

    /// A fake clock: a creature's update costs `cost(o)` microseconds, advanced by `run`.
    struct Fake {
        now: std::cell::Cell<i64>,
    }

    fn pass(s: &mut AiSlice, l: &[Vec<u32>; 5], cost: impl Fn(u32) -> i64, loading: bool) -> Vec<u32> {
        let f = Fake { now: 0.into() };
        s.pass(
            l,
            &mut || f.now.get(),
            &mut |o| f.now.set(f.now.get() + cost(o)),
            loading,
        )
    }

    /// `Clock::Microseconds` (0x004BFFF0, `EngineServices::GetMicroseconds` 0x004BFF40): the counter times 1,000,000 over its
    /// frequency, so two reads a known wait apart differ by that wait in microseconds, not in milliseconds or counter ticks.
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

    /// Fixture: a cursor left past the end of a list that shrank.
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

    /// `LevelList::NextObject` (0x0064AC10): the cursor steps first, then is read (0x0064AC25), so from a fresh cursor of 0
    /// the calls give the second entry, the third, then wrap to the first (the JL at 0x0064AC2C), round-robin.
    #[test]
    fn level_list_next_object_steps_through_the_list_in_order_and_wraps() {
        let mut s = AiSlice::default();
        let list = FIXTURE_IDS;
        let got: Vec<Option<u32>> = (0..4).map(|_| s.next_object(1, &list, &|_| true)).collect();
        assert_eq!(
            got,
            vec![
                Some(FIXTURE_IDS[1]),
                Some(FIXTURE_IDS[2]),
                Some(FIXTURE_IDS[0]),
                Some(FIXTURE_IDS[1])
            ]
        );
        assert_eq!(s.cursors[0], 0, "another level's cursor is its own");
    }

    /// `LevelList::NextObject` (0x0064AC10): a cursor at or past the length goes back to 0, by a compare (0x0064AC2C), not a
    /// remainder: a cursor of 4 on a list of 3 gives the first entry, not the second (4 % 3 = 1).
    #[test]
    fn level_list_next_object_restarts_at_the_first_when_the_cursor_is_past_the_length() {
        let mut s = AiSlice::default();
        s.cursors[1] = STALE_CURSOR;
        let list = FIXTURE_IDS;
        assert_eq!(s.next_object(1, &list, &|_| true), Some(FIXTURE_IDS[0]));
        assert_eq!(s.next_object(1, &list, &|_| true), Some(FIXTURE_IDS[1]));
    }

    /// `LevelList::NextObject` (0x0064AC10): an id without an object (`GetGameObjectById` null, 0x0064AC5D) gives none, but
    /// the cursor has stepped onto it, so the next call goes on from the entry after it.
    #[test]
    fn level_list_next_object_ends_the_pass_for_an_id_without_an_object() {
        let mut s = AiSlice::default();
        let list = FIXTURE_IDS;
        let exists = |id: u32| id != FIXTURE_IDS[1];
        assert_eq!(s.next_object(1, &list, &exists), None);
        assert_eq!(s.cursors[1], 1, "the cursor has stepped on");
        assert_eq!(s.next_object(1, &list, &exists), Some(FIXTURE_IDS[2]));
    }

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
        // 192 us at 50 each: the clock reads 0, 50, 100, 150 (within) before the first four and 200 (over) before the fifth.
        let counts: Vec<usize> = (0..9).map(|_| pass(&mut s, &l, |_| 50, false).len()).collect();
        assert!(counts.iter().all(|n| *n == 4), "{counts:?}");
        // Every creature came round in 9 frames' 36 updates: each 4 times, none starved.
        let mut seen = [0; 10];
        let mut s = AiSlice::default();
        for _ in 0..9 {
            for o in pass(&mut s, &l, |_| 50, false) {
                seen[o as usize] += 1;
            }
        }
        assert!(seen[1..].iter().all(|n| *n == 4), "{seen:?}");
    }

    #[test]
    fn the_clock_is_read_before_the_creature_so_the_one_that_crosses_the_budget_still_runs() {
        // Budget 192; each costs 100: the second is taken at 100 (within), the third at 200 (over): two run.
        let mut s = AiSlice::default();
        assert_eq!(pass(&mut s, &lists(1, 9), |_| 100, false).len(), 2);
    }

    #[test]
    fn the_first_creature_updates_whatever_the_cost() {
        let mut s = AiSlice::default();
        let l = lists(0, 5);
        assert_eq!(pass(&mut s, &l, |_| 100_000, false).len(), 1);
    }

    #[test]
    fn a_free_creature_takes_no_budget_so_a_whole_level_updates() {
        let mut s = AiSlice::default();
        let mut ran = pass(&mut s, &lists(1, 9), |_| 0, false);
        ran.sort_unstable();
        assert_eq!(ran, (1..=9).collect::<Vec<_>>());
    }

    #[test]
    fn an_overrun_cuts_the_levels_after_it() {
        let mut s = AiSlice::default();
        let mut l = lists(1, 9);
        l[4] = vec![100];
        // Level 4 costs 3500: 500 over its 3000, so level 1's 192 is cut to 0 and only its first updates.
        let ran = pass(&mut s, &l, |o| if o == 100 { 3500 } else { 50 }, false);
        assert_eq!(ran.iter().filter(|o| **o != 100).count(), 1);
    }

    #[test]
    fn the_overrun_is_carried_whole_and_cuts_a_level_only_by_what_is_over() {
        // Level 4 costs 3100: 100 over. Level 1's budget is 192 - 100 = 92: at 50 each the clock reads 0, 50, 100: two run.
        let mut s = AiSlice::default();
        let mut l = lists(1, 9);
        l[4] = vec![100];
        let ran = pass(&mut s, &l, |o| if o == 100 { 3100 } else { 50 }, false);
        assert_eq!(ran.iter().filter(|o| **o != 100).count(), 2);
        // Under its budget a level carries nothing: 2900 costs the next level its whole 192 (four at 50).
        let mut s = AiSlice::default();
        let ran = pass(&mut s, &l, |o| if o == 100 { 2900 } else { 50 }, false);
        assert_eq!(ran.iter().filter(|o| **o != 100).count(), 4);
    }

    #[test]
    fn the_overruns_of_several_levels_add_up() {
        // Level 4 over by 100, level 3 (1200) over by 200: level 1's 192 is cut to 0 (negative budgets are 0).
        let mut s = AiSlice::default();
        let mut l = lists(1, 9);
        l[4] = vec![100];
        l[3] = vec![101];
        let cost = |o: u32| match o {
            100 => 3100,
            101 => 1400,
            _ => 50,
        };
        let ran = pass(&mut s, &l, cost, false);
        assert_eq!(ran.iter().filter(|o| **o < 100).count(), 1);
    }

    /// `World_Update` (0x0064B010) cuts a level's overrun against its full table budget, not the budget the carry left it
    /// (0x0064B1B5 `SUB EAX, [ECX]`, the table's entry): level 4 runs 100 over its 3000, so level 3 is left 1100 of its
    /// 1200; it spends 1150, over what it was left but within its table's 1200, and adds nothing to the carry. Level 1 is
    /// cut by the 100 alone: 92 of its 192, at 50 each the clock reads 0, 50, 100, so two run (not one, as a carry of 150
    /// would leave).
    #[test]
    fn world_update_counts_a_levels_overrun_against_its_full_budget() {
        let mut s = AiSlice::default();
        let mut l = lists(1, 9);
        l[4] = vec![100];
        l[3] = vec![101];
        let cost = |o: u32| match o {
            100 => LEVEL_BUDGET_US[4] + 100,
            101 => LEVEL_BUDGET_US[3] - 50,
            _ => 50,
        };
        let ran = pass(&mut s, &l, cost, false);
        assert_eq!(ran.iter().filter(|o| **o < 100).count(), 2, "{ran:?}");
    }

    /// `World_Update` (0x0064B010) walks the levels from the table's last entry down (0x0064B06B, the pointer moved back 4 and
    /// the list back 0x14 a level, 0x0064B1BF-0x0064B1C4): every object of level 4 runs before any of 3, and so on to 0.
    #[test]
    fn world_update_walks_the_levels_from_4_down_to_0() {
        let mut w = crate::world::World::default();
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

    /// `World_Update` (0x0064B010) passes by an object whose active byte (+0x2C5) is clear (0x0064B14E, no update) and goes
    /// on with the level. It keeps its place: taken first from the cursor, it is the level's first object, so the walk
    /// ends when the list comes round to it again (0x0064B141), each of the others run once.
    #[test]
    fn world_update_passes_an_inactive_object_by_and_goes_on() {
        let mut w = crate::world::World::default();
        fake_clock(&mut w);
        let ids = creatures(&mut w, 2, 3);
        w.activity_mut(ids[1]).unwrap().active = false;
        let mut ran = Vec::new();
        run_pass(&mut w, 16.0, false, &mut |w, id| {
            if id != w.hero() {
                ran.push(id)
            }
        });
        // The cursor steps from 0 before it reads: ids[1] is taken first (and passed by), then ids[2] and ids[0].
        assert_eq!(ran, vec![ids[2], ids[0]]);
    }

    #[test]
    fn loading_updates_each_once() {
        let mut s = AiSlice::default();
        let l = lists(1, 9);
        let mut ran = pass(&mut s, &l, |_| 50, true);
        ran.sort_unstable();
        assert_eq!(ran, (1..=9).collect::<Vec<_>>());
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

    /// Gives the world a fake clock, which the tests move on as the creatures' updates "cost".
    fn fake_clock(w: &mut crate::world::World) -> std::sync::Arc<std::sync::atomic::AtomicI64> {
        let t = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let c = t.clone();
        w.slice_mut()
            .set_clock(move || c.load(std::sync::atomic::Ordering::Relaxed));
        t
    }

    /// A frame's pass in which each creature's update costs `cost(id)` microseconds of the fake clock; the ids it ran
    /// (but the hero, whom every world has, at the controlled creature's level 4, costing nothing).
    fn frame(
        w: &mut crate::world::World,
        clock: &std::sync::atomic::AtomicI64,
        ms: f32,
        cost: &dyn Fn(u32) -> i64,
    ) -> Vec<u32> {
        let mut ran = Vec::new();
        run_pass(w, ms, false, &mut |w, id| {
            if id != w.hero() {
                ran.push(id);
                clock.fetch_add(cost(id), std::sync::atomic::Ordering::Relaxed);
            }
        });
        ran
    }

    fn creatures(w: &mut crate::world::World, level: i32, n: usize) -> Vec<u32> {
        let area = w.place(w.hero()).unwrap().area;
        (0..n)
            .map(|i| {
                let id = w.add(
                    crate::world::state::object::ObjectType::Creature,
                    &format!("c{level}_{i}"),
                    "",
                    area,
                    Vec3::ZERO,
                );
                w.activity_mut(id).unwrap().active = true;
                crate::ai::ai_level::store_ai_level(w, id, level);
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

    /// The budget is measured in the loop (World_Update 0x0064B010): the updates before a creature are on the clock read
    /// before it. Nine creatures of 50 us in level 1's 192: four run (the clock reads 0, 50, 100, 150, then 200), and the
    /// fifth is untouched this frame (not due, no time, its ObjectTimer unread) and runs next frame, right after the level's
    /// always-run first one, from the cursor where the measurement stopped it (`LevelList::NextObject` 0x0064AC10, +0x10).
    #[test]
    fn a_budget_spent_after_a_creature_leaves_the_next_for_the_next_frame() {
        let mut w = crate::world::World::default();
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
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let ids = creatures(&mut w, 0, 5);
        assert_eq!(frame(&mut w, &clock, 16.0, &|_| 100_000).len(), 1);
        assert_eq!(ids.iter().filter(|i| !w.update_skipped(**i)).count(), 1);
    }

    #[test]
    fn a_creature_that_skipped_frames_is_given_them_all_at_its_turn() {
        // 0x006FA1D0: the ObjectTimer is the world time since the creature's last update; the first update only sets it.
        let mut w = crate::world::World::default();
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

    #[test]
    fn the_first_creature_of_a_level_updates_every_frame_and_a_short_level_all() {
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let few = creatures(&mut w, 2, 3);
        for _ in 0..4 {
            frame(&mut w, &clock, 16.0, &|_| 0);
            assert!(few.iter().all(|i| !w.update_skipped(*i)));
        }
    }

    #[test]
    fn lists_keep_the_order_the_creatures_joined() {
        let mut w = crate::world::World::default();
        // The slice's clock is a test's (the real one is the module doc's): left still, every update costs
        // nothing, so each creature is reached as the rule says whatever the machine's load.
        fake_clock(&mut w);
        let a = creatures(&mut w, 1, 2);
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert_eq!(w.slice().list(1), a.as_slice());
        // One leaves the level and a new one joins: the list keeps the order of the rest and appends the newcomer.
        crate::ai::ai_level::store_ai_level(&mut w, a[0], 2);
        let b = creatures(&mut w, 1, 1);
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert_eq!(w.slice().list(1), &[a[1], b[0]]);
        assert_eq!(w.slice().list(2), &[a[0]]);
    }

    /// A level list changes only in `AIMaster::SetAILevel` (0x0064B400, `LevelList::AddUnique` 0x0064B2B0 a `push_back`) and
    /// `ClearAILevel` (0x0064B240), in the order of the calls: a placeable joins level 0 as it is made (`SetAILevel(this, 0)`
    /// in `CCPlaceable::InitFields`, the call at 0x0074EF7A), so it is listed before any frame, and a creature of a lower id
    /// set to that level after it takes its turn behind it.
    #[test]
    fn set_ai_level_0x0064b400_lists_an_object_at_the_call_in_call_order() {
        let mut w = crate::world::World::default();
        fake_clock(&mut w);
        let c = unlevelled(&mut w, 1)[0];
        let area = w.place(w.hero()).unwrap().area;
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            area,
            Vec3::ZERO,
        );
        assert!(c < p, "fixture: the creature has the lower id");
        assert_eq!(w.slice().list(0), &[p], "listed as it is made, before any frame");
        crate::ai::ai_level::store_ai_level(&mut w, c, 0);
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert_eq!(w.slice().list(0), &[p, c], "the frame keeps the calls' order");
    }

    /// `CCObject::SetAILevel` (0x00699FC0) stores the level and touches no list, and nothing in `World_Update` (0x0064B010)
    /// lists an object: after the instance read's lone call (0x0069B18B) the object is in no list for the level it holds,
    /// this frame and the next, until `AIMaster::SetAILevel` (0x0064B400) moves it.
    #[test]
    fn world_update_0x0064b010_lists_no_object_the_store_alone_gave_a_level() {
        let mut w = crate::world::World::default();
        fake_clock(&mut w);
        let c = unlevelled(&mut w, 1)[0];
        let read = crate::world::area::InstanceReactions {
            ai_level: Some(3),
            ..Default::default()
        };
        w.read_instance_reactions(c, &read);
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert!(w.slice().list(3).is_empty(), "a frame lists nothing");
        crate::ai::ai_level::store_ai_level(&mut w, c, 3);
        assert_eq!(w.slice().list(3), &[c]);
    }

    /// Each class's destructor takes the object off its level's list (`AIMaster::ClearAILevel` 0x0064B240, called by
    /// `CCPlaceable`'s 0x00751160, `CCTrigger`'s 0x0079ADD0, `CCAreaOfEffectObject`'s 0x007E5770, `CCCreature`'s 0x006BAFE0
    /// and `CCItem`'s 0x00755F60): a destroyed placeable is off list 0 at once, with no frame between.
    #[test]
    fn clear_ai_level_0x0064b240_takes_a_destroyed_object_off_its_list_at_once() {
        let mut w = crate::world::World::default();
        let area = w.place(w.hero()).unwrap().area;
        let kept = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "k",
            "",
            area,
            Vec3::ZERO,
        );
        for kind in [
            crate::world::state::object::ObjectType::Placeable,
            crate::world::state::object::ObjectType::Trigger,
        ] {
            let gone = w.add(kind, "g", "", area, Vec3::ZERO);
            assert_eq!(w.slice().list(0), &[kept, gone], "{kind:?}: listed as it is made");
            w.destroy(gone);
            assert_eq!(w.slice().list(0), &[kept], "{kind:?}");
        }
    }

    /// Creatures holding no level (+0x2B0 -1) and in no list, so their lists are what `set_ai_level` makes of them: placed,
    /// they were given one (SetLocation 0x00696F90 runs `UpdateAILevel`), which `ClearAILevel` (0x0064B240) takes back.
    fn unlevelled(w: &mut crate::world::World, n: usize) -> Vec<u32> {
        let area = w.place(w.hero()).unwrap().area;
        (0..n)
            .map(|i| {
                let id = w.add(
                    crate::world::state::object::ObjectType::Creature,
                    &format!("u{i}"),
                    "",
                    area,
                    Vec3::ZERO,
                );
                crate::ai::ai_level::clear_ai_level(w, id);
                id
            })
            .collect()
    }

    /// `LevelList::Remove` (0x0064B210), reached through `AIMaster::ClearAILevel` (0x0064B240) as `SetAILevel` (0x0064B400)
    /// moves an object to another level: the object listed is erased from its old level's list.
    #[test]
    fn level_list_remove_erases_a_listed_object() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 1);
        crate::ai::ai_level::set_ai_level(&mut w, ids[0], 1);
        assert_eq!(w.slice().list(1), &[ids[0]]);
        w.activity_mut(ids[0]).unwrap().ai_level.lock = false;
        crate::ai::ai_level::set_ai_level(&mut w, ids[0], 2);
        assert!(w.slice().list(1).is_empty());
        assert_eq!(w.slice().list(2), &[ids[0]]);
    }

    /// `~CCCreature` (0x006BAFE0) clears the creature's AI level (`AIMaster::ClearAILevel` 0x0064B240, CALL 0x006BB20F):
    /// it leaves its level's list as it is destroyed, not at the next frame, and the rest keep their order.
    #[test]
    fn creature_destructor_0x006bafe0_takes_the_creature_off_its_level_list() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 3);
        for id in &ids {
            crate::ai::ai_level::set_ai_level(&mut w, *id, 1);
        }
        assert_eq!(w.slice().list(1), ids.as_slice(), "fixture: listed");
        w.destroy(ids[1]);
        assert_eq!(w.slice().list(1), &[ids[0], ids[2]]);
    }

    /// `VectorRemoveValue` (0x004E9640) is `std::remove` then `erase`: the objects left keep the order they had.
    #[test]
    fn level_list_remove_keeps_the_order_of_the_rest() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 4);
        for id in &ids {
            crate::ai::ai_level::set_ai_level(&mut w, *id, 1);
        }
        w.activity_mut(ids[1]).unwrap().ai_level.lock = false;
        crate::ai::ai_level::set_ai_level(&mut w, ids[1], 2);
        assert_eq!(w.slice().list(1), &[ids[0], ids[2], ids[3]]);
    }

    /// `std::remove` (0x0086B2A0) compacts out every element equal to the value: a list holding the object twice loses
    /// both.
    #[test]
    fn level_list_remove_erases_every_copy() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        w.slice_mut().lists[1] = vec![a, b, a, c, a];
        crate::ai::ai_level::store_ai_level(&mut w, a, 1);
        crate::ai::ai_level::set_ai_level(&mut w, a, 2);
        assert_eq!(w.slice().list(1), &[b, c]);
        assert_eq!(w.slice().list(2), &[a]);
    }

    /// `VectorContains` (0x008663A0) answering 0 skips the erase (`JNZ 0x0064B22D`): an object holding a level whose list
    /// does not have it leaves that list as it was, and still stores its new level.
    #[test]
    fn level_list_remove_leaves_the_list_for_an_object_not_in_it() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 3);
        crate::ai::ai_level::set_ai_level(&mut w, ids[0], 1);
        crate::ai::ai_level::set_ai_level(&mut w, ids[1], 1);
        crate::ai::ai_level::store_ai_level(&mut w, ids[2], 1);
        crate::ai::ai_level::set_ai_level(&mut w, ids[2], 2);
        assert_eq!(w.slice().list(1), &[ids[0], ids[1]]);
        assert_eq!(w.slice().list(2), &[ids[2]]);
        assert_eq!(w.activity(ids[2]).unwrap().ai_level.level, 2);
    }

    /// `LevelList::AddUnique` (0x0064B2B0), reached through `SetAILevel` (0x0064B400): an object not in the level's list
    /// (`VectorIndexOf` 0x0063C4B0 gives -1) is `push_back`ed, after those already there, in their order.
    #[test]
    fn level_list_add_unique_appends_an_object_not_listed() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 3);
        crate::ai::ai_level::set_ai_level(&mut w, ids[0], 1);
        crate::ai::ai_level::set_ai_level(&mut w, ids[1], 1);
        assert_eq!(w.slice().list(1), &[ids[0], ids[1]]);
        crate::ai::ai_level::set_ai_level(&mut w, ids[2], 1);
        assert_eq!(w.slice().list(1), &[ids[0], ids[1], ids[2]]);
    }

    /// An object `VectorIndexOf` (0x0063C4B0) finds in the list is not pushed again (`JNZ 0x0064B2CE`): the list keeps its
    /// length and order, the object its place.
    #[test]
    fn level_list_add_unique_leaves_the_list_for_an_object_already_in_it() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        // `a` holds no level (so `ClearAILevel` takes it from no list) yet is listed at level 2.
        w.slice_mut().lists[2] = vec![b, a, c];
        crate::ai::ai_level::set_ai_level(&mut w, a, 2);
        assert_eq!(w.slice().list(2), &[b, a, c]);
    }

    /// `AddUnique` answers 1 whether it appended or not (0x0064B2CE), so `SetAILevel` (`TEST EBX, EBX` 0x0064B458) always
    /// stores the new level through slot 0x150: an object already listed still holds the level.
    #[test]
    fn level_list_add_unique_lets_the_level_be_stored_for_an_object_already_listed() {
        let mut w = crate::world::World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        w.slice_mut().lists[2] = vec![a, b];
        crate::ai::ai_level::set_ai_level(&mut w, a, 2);
        assert_eq!(w.activity(a).unwrap().ai_level.level, 2);
        assert_eq!(w.slice().list(2), &[a, b]);
    }

    /// The `ObjectTimer` is the world time since the creature's own last update (0x006FA1D0), whatever kept the update from
    /// running: a creature that left the AI levels for a while is handed all of it at its next update; an inactive one none
    /// of its inactive time (`SetActive` sets the timer again as it is reactivated), and is passed by (0x0064B12F).
    #[test]
    fn time_off_the_pass_is_handed_back_but_inactive_time_is_not() {
        let mut w = crate::world::World::default();
        // The slice's clock is a test's (the real one is the module doc's): left still, every update costs
        // nothing, so each creature is reached as the rule says whatever the machine's load.
        fake_clock(&mut w);
        let ids = creatures(&mut w, 1, 2);
        let (away, asleep) = (ids[0], ids[1]);
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert!(ids.iter().all(|i| w.update_ms(*i, 16.0) == 16.0));
        crate::ai::ai_level::clear_ai_level(&mut w, away);
        w.activity_mut(asleep).unwrap().active = false;
        for _ in 0..3 {
            let mut ran = Vec::new();
            run_pass(&mut w, 16.0, false, &mut |w, id| {
                if id != w.hero() {
                    ran.push(id)
                }
            });
            assert!(ran.is_empty() && w.update_skipped(away) && w.update_ms(asleep, 16.0) == 0.0);
        }
        crate::ai::ai_level::store_ai_level(&mut w, away, 1);
        w.activity_mut(asleep).unwrap().active = true;
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert_eq!(w.update_ms(away, 16.0), 64.0);
        assert_eq!(w.update_ms(asleep, 16.0), 16.0);
    }

    /// `ObjectTimer::Update` (0x006FA1D0) keeps only `SubtractTimes`' milliseconds (outMs to +8 at 0x006FA252): a creature's
    /// update after a world-timer day and 250 ms is given 250, in the pass and out of it alike.
    #[test]
    fn object_timer_update_0x006fa1d0_drops_whole_days() {
        let mut w = crate::world::World::default();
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
        assert_eq!(w.slice_mut().object_timer_update(out_of_turn), 250.0);
        assert_eq!(
            w.slice_mut().object_timer_update(out_of_turn),
            0.0,
            "set again: the next counts from here"
        );
    }

    /// `ObjectTimer::Update` (0x006FA1D0) hands out whole milliseconds of the world clock, and `UpdateMovement` (0x006BB890)
    /// truncates its dt with `ftol` (0x006BB8B9): a frame of 16.9 ms gives 16, and the fraction is not lost across frames.
    #[test]
    fn the_update_is_given_whole_milliseconds_and_keeps_the_fraction() {
        assert_eq!(ms_of(0.0169), 16.0);
        let mut w = crate::world::World::default();
        // The slice's clock is a test's (the real one is the module doc's): left still, every update costs
        // nothing, so each creature is reached as the rule says whatever the machine's load.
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
        let mut w = crate::world::World::default();
        // The slice's clock is a test's (the real one is the module doc's): left still, every update costs
        // nothing, so each creature is reached as the rule says whatever the machine's load.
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
        let mut w = crate::world::World::default();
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
        // Not profiling: no part is timed and no report kept.
        w.slice_mut().set_profiling(false);
        assert!(w.slice().time_part(boss, "search").is_none());
        run_pass(&mut w, 16.0, false, &mut |_, _| {});
        assert!(w.slice().report().is_none());
    }

    #[test]
    fn cheap_creatures_do_not_starve_a_costly_one() {
        // Sixty creatures at 2 us and a wolf at 40 in level 1: the wolf is reached every frame or two.
        let mut w = crate::world::World::default();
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

    /// `EngineServices::GetMicroseconds` (0x004BFF40), as `Clock::Microseconds` (0x004BFFF0) returns it: 0 where the counter
    /// or its frequency cannot be read; the count scaled to microseconds where they can.
    #[test]
    fn clock_microseconds_0x004bfff0_is_0_when_the_counter_cannot_be_read() {
        assert_eq!(get_microseconds(None), 0);
        assert_eq!(get_microseconds(Some((5, 0))), 0);
        assert_eq!(get_microseconds(Some((30, 10))), 3 * US_PER_SECOND as i64);
    }
}
