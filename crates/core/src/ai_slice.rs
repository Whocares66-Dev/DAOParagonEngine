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
//! selection ring; then the `VfxManager` and the animation manager. That function has a throttle of its own, [`crate::creature_throttle`]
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
//! Here the pass is written against an injected clock and an injected "run this creature" ([`AiSlice::pass`]), so the rule is
//! the exe's and the tests keep their own time. What the app gives it is [`begin_frame`]'s virtual clock, which advances by
//! what each creature's update was measured to cost the last time it ran: the update's work is spread over systems that run
//! after the pass, so it cannot be timed inside it. Each of those systems times its own part of the creature's update with
//! [`SliceState::time`] (a guard on `std::time::Instant`'s microseconds); the parts are summed per creature and become that
//! creature's charge at the next frame's pass. This is the exe's measure one update late: the same work, the same clock.
//! A creature whose update has not run yet costs 0, so the first frame updates everybody, as the exe's clock would in the
//! few microseconds before the work starts to count.
//!
//! What the exe does once a frame outside the spans, before the pass: `AIMaster::Update` (0x0064AF00, the events' delivery,
//! so the scripts they run) and `CCArea::RebuildCreatureTree` (0x00686C10, perception's tree); after it,
//! `CCModule::UpdateAreaList` (0x005FE200). Inside a creature's span, besides slots 0x15c and 0x64: `NextObject`'s lookup and
//! the AIMaster's script context reset (0x0064B10D-0x0064B135), a few stores. The party's update (the follow, every 0.5 s)
//! and the melee rings' refresh are the update's own, so they wait for its turn and are charged to it
//! ([`crate::party::follow::party_follow`], [`crate::combat::melee_ring::refresh_bodies`]). `PARAGON_SLICE_PROFILE` makes
//! [`begin_frame`] keep a [`FrameReport`] of each pass ([`SliceState::set_profiling`]).

/// The whole milliseconds of a time in seconds, as `CCCreature::UpdateMovement` (0x006BB890) makes the client update's: the
/// double 1000.0 at 0x00AEBC00, multiplied at 0x006BB8B3, then `ftol` at 0x006BB8B9 (truncated toward zero).
pub fn ms_of(secs: f32) -> f32 {
    (secs * MS_PER_SECOND).trunc()
}

/// The double 1000.0 at 0x00AEBC00 (`CCCreature::UpdateMovement` 0x006BB890, at 0x006BB8B3).
const MS_PER_SECOND: f32 = 1000.0;

/// The budget of each level in microseconds, level 0 first (0x00B06AFC to 0x00B06B0C).
pub const LEVEL_BUDGET_US: [i64; 5] = [128, 192, 480, 1200, 3000];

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

    /// One frame's pass (`World_Update` 0x0064B010): the creatures it considers, in the order it does. `lists` holds each
    /// level's creatures (index = level); `clock` is `Clock::Microseconds`; `run` does a creature's update (the exe skips one
    /// whose active byte +0x2C5 is clear before it calls slot 0x15c: `run` is called for it all the same and the host skips
    /// it, so its place in the round-robin is kept); `loading` is the loading game mode, where every creature updates once.
    pub fn pass(
        &mut self,
        lists: &[Vec<u32>; 5],
        clock: &mut dyn FnMut() -> i64,
        run: &mut dyn FnMut(u32),
        loading: bool,
    ) -> Vec<u32> {
        let mut ran = Vec::new();
        let mut carry = 0_i64;
        for level in (0..5).rev() {
            let list = &lists[level];
            let t0 = clock();
            let budget = (LEVEL_BUDGET_US[level] - carry).max(0);
            let mut first_obj = None;
            let mut first = true;
            loop {
                if !(first || loading || clock() - t0 <= budget) {
                    break;
                }
                let Some(o) = self.next(level, list) else { break };
                if first {
                    first_obj = Some(o);
                } else if Some(o) == first_obj {
                    break;
                }
                ran.push(o);
                run(o);
                first = false;
            }
            // The overrun is counted against the level's own budget, not the reduced one (0x0064B0F8).
            carry += (clock() - t0 - LEVEL_BUDGET_US[level]).max(0);
        }
        ran
    }
}

/// Times parts of a creature's update with an injected clock (microseconds, monotonic) and sums them per creature.
/// Cheap to clone: the guards [`SliceState::time`] gives hold it, so they borrow nothing of the world.
#[derive(Clone)]
struct Meter(std::sync::Arc<MeterInner>);

struct MeterInner {
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    spent: std::sync::Mutex<std::collections::HashMap<u32, i64>>,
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
            spent: Default::default(),
            profiling: Default::default(),
            parts: Default::default(),
        }))
    }
    fn take(&self) -> std::collections::HashMap<u32, i64> {
        std::mem::take(&mut *self.0.spent.lock().unwrap_or_else(|e| e.into_inner()))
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

/// A part of a creature's update being timed: its microseconds are added to the creature's charge when it is dropped.
#[must_use = "the time is taken when the guard is dropped"]
pub struct Timed {
    meter: Meter,
    id: u32,
    start: i64,
}

impl Drop for Timed {
    fn drop(&mut self) {
        let spent = ((self.meter.0.clock)() - self.start).max(0);
        *self
            .meter
            .0
            .spent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(self.id)
            .or_insert(0) += spent;
    }
}

/// A named part of a creature's update timed for the profile alone ([`SliceState::time_part`]): it charges nothing, the
/// part being inside a [`Timed`] already.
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
    /// The microseconds the pass charged in the level: the sum of the charges of the creatures it ran.
    pub charged_us: i64,
}

/// One creature of a frame's pass, for the profile.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureReport {
    pub id: u32,
    pub level: usize,
    /// Whether the pass reached it this frame.
    pub reached: bool,
    /// What it is charged: its last update's measured cost.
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
    /// The world clock in milliseconds as the frames have moved it ([`begin_frame`]'s `frame_ms` summed): `EC::WorldTimer`'s
    /// reading, whole milliseconds of which `ObjectTimer::Update` (0x006FA1D0) takes.
    clock_ms: f64,
    /// The `ObjectTimer` (`CCObject` +0x2B8) of each creature: the world clock at its last `ObjectTimer::Update`. A creature
    /// absent here has not had its first update (see [`begin_frame`]).
    last_ms: std::collections::HashMap<u32, f64>,
    /// `ObjectTimer` +8 of the creatures updated this frame: the milliseconds since each one's last update.
    dt_ms: std::collections::HashMap<u32, f32>,
    /// The parts of the creatures' updates, timed ([`SliceState::time`]) and summed per creature.
    meter: Meter,
    /// What each creature's last update was measured to cost, in microseconds: what the pass charges it.
    cost_us: std::collections::HashMap<u32, i64>,
    /// The creatures whose byte +0xCFC is set (`CCCreature::UpdateByte0xCFC` 0x006A42E0), as the host last made them
    /// ([`SliceState::set_flagged`]); `None` before it has (a headless world, a test): every creature is taken as flagged.
    flagged: Option<std::collections::HashSet<u32>>,
    /// The last pass's profile, made only while profiling ([`SliceState::set_profiling`]).
    report: Option<FrameReport>,
    /// The parts timed in the updates the last report's charges came from.
    last_parts: std::collections::HashMap<(u32, &'static str), i64>,
    /// The creatures the last pass ran, in the order it ran them: level 4 to 0, each level round-robin from its cursor
    /// (`World_Update` 0x0064B010). [`crate::world::World::update_order`] gives the per-creature phases this order.
    order: Vec<u32>,
    /// This frame's client pass (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160 behind `ThrottleUpdate` 0x006A5200), as the
    /// host's gate made it ([`SliceState::set_client_pass`]): the seconds each creature's slot 0x160 runs with, `None` for a
    /// throttled or unlisted one. A creature the host has no gate for runs with the frame's time while listed. `None` before
    /// the host has said (a headless world, a test).
    client: Option<std::collections::HashMap<u32, Option<f32>>>,
}

impl SliceState {
    /// Times a named part of a creature's update for the profile alone (a route search inside the command step): nothing
    /// unless profiling, and never a charge.
    pub fn time_part(&self, id: u32, part: &'static str) -> Option<TimedPart> {
        self.meter.profiling().then(|| TimedPart {
            meter: self.meter.clone(),
            key: (id, part),
            start: (self.meter.0.clock)(),
        })
    }

    /// Makes [`begin_frame`] keep a [`FrameReport`] of each pass, and the named parts be timed.
    pub fn set_profiling(&mut self, on: bool) {
        self.meter.0.profiling.store(on, std::sync::atomic::Ordering::Relaxed);
        if !on {
            self.report = None;
        }
    }

    /// The last pass's profile, while profiling (none for a frame the world did not update).
    pub fn report(&self) -> Option<&FrameReport> {
        self.report.as_ref()
    }

    /// Times a part of the creature's update until the guard drops (see the module). Each system that does a part of
    /// `CCCreature::Update` takes one per creature it updates, after its `update_skipped` test.
    pub fn time(&self, id: u32) -> Timed {
        Timed {
            meter: self.meter.clone(),
            id,
            start: (self.meter.0.clock)(),
        }
    }

    /// Gives the timing another clock (microseconds, monotonic): for tests.
    pub fn set_clock(&mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) {
        let profiling = self.meter.profiling();
        self.meter = Meter::new(clock);
        self.set_profiling(profiling);
    }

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

    /// The host's answer for `UpdateByte0xCFC` this frame: the creatures whose model is flagged ([`crate::creature_throttle::flagged`]).
    pub fn set_flagged(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.flagged = Some(ids.into_iter().collect());
    }

    /// The creature's byte +0xCFC. The throttle ([`crate::creature_throttle`]) and the approach's standing limit
    /// (`approach::fighting`) read it. Before the host has said, set.
    pub fn is_flagged(&self, id: u32) -> bool {
        self.flagged.as_ref().is_none_or(|f| f.contains(&id))
    }

    /// The creatures of a level, in list order (for tests and traces).
    pub fn list(&self, level: usize) -> &[u32] {
        &self.lists[level]
    }

    /// The creatures the last pass ran, in its order.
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
    // What last frame's updates cost, as the systems timed them: the charge of each creature that was due.
    let spent = state.meter.take();
    for id in state.due.iter().flatten() {
        state.cost_us.insert(*id, spent.get(id).copied().unwrap_or(0));
    }
    let profiling = state.meter.profiling();
    if profiling {
        let parts = state.meter.take_parts();
        // A creature's parts are those of the update its charge came from: kept until it updates again.
        let ran: std::collections::HashSet<u32> = state.due.iter().flatten().copied().collect();
        state.last_parts.retain(|(id, _), _| !ran.contains(id));
        state.last_parts.extend(parts);
    }
    state.report = None;
    if world.world_held() || !world.interface.game_mode.runs_world() || world.paused() {
        state.due = Some(Default::default());
        state.order.clear();
        world.slice = state;
        return;
    }
    sync_lists(world, &mut state);
    let lists = state.lists.clone();
    state.cost_us.retain(|id, _| lists.iter().flatten().any(|l| l == id));
    state
        .last_parts
        .retain(|(id, _), _| lists.iter().flatten().any(|l| l == id));
    // The pass's clock moves by each creature's charge as it is run.
    let now = std::cell::Cell::new(0_i64);
    let costs = &state.cost_us;
    let ran = state.slice.pass(
        &lists,
        &mut || now.get(),
        &mut |o| {
            if world.get(o).is_some_and(|x| x.active) {
                now.set(now.get() + costs.get(&o).copied().unwrap_or(0));
            }
        },
        loading,
    );
    let due: std::collections::HashSet<u32> = ran.iter().copied().collect();
    if profiling {
        let active = |id: &u32| world.get(*id).is_some_and(|x| x.active);
        state.report = Some(report(&lists, &due, &state.cost_us, &state.last_parts, &active));
    }
    // The ObjectTimer is the world time since the creature's own last `ObjectTimer::Update`, so it keeps counting for a
    // creature the pass does not reach (sliced out, or at level -1) and for a conversation's participant, whose update
    // returns before its timer is read (0x006BE500-0x006BE51C, then 0x006BE58D): the first update after the conversation is
    // given all of it. An inactive creature's update returns before it too, but `CCObject::SetActive` (0x00698CD0) runs
    // `ObjectTimer::Update` on each change of the byte, so the timer's next reading counts from the reactivation: its
    // inactive time is never handed out (at the frame's grain: the reactivation's frame is given whole).
    // 0x006BE4D9 `CMP byte [ESI+0x2C5], 0; JZ 0x006BE95D` and 0x006BE515 `CALL GameModeDialog::IsParticipant`,
    // 0x006BE51C `JNZ 0x006BE95D` both jump past 0x006BE58D `CALL ObjectTimer::Update`. The timer's +8 is
    // `EC::WorldTimer::SubtractTimes` of the world time now and at the last update (0x006FA1D0), whole milliseconds, so a
    // frame's fraction is not lost but carried in the clock; the first update (+0 and +4 both 0) only sets the reading.
    state.clock_ms += f64::from(frame_ms);
    let now = state.clock_ms;
    state.last_ms.retain(|id, _| world.get(*id).is_some());
    for (id, last) in &mut state.last_ms {
        if !world.get(*id).is_some_and(|o| o.active) {
            *last = now;
        }
    }
    for &id in &ran {
        if world.is_frozen(id) || !world.get(id).is_some_and(|o| o.active) {
            continue;
        }
        let dt = state
            .last_ms
            .get(&id)
            .map_or(0.0, |last| (now.floor() - last.floor()) as f32);
        state.last_ms.insert(id, now);
        state.dt_ms.insert(id, dt);
    }
    state.order = ran;
    state.due = Some(due);
    world.slice = state;
}

/// The profile of a pass: the pass's virtual clock moves only by the charges of the active creatures it runs, so a level's
/// elapsed time is their sum, and its budget and carry follow as in [`AiSlice::pass`].
fn report(
    lists: &[Vec<u32>; 5],
    due: &std::collections::HashSet<u32>,
    cost_us: &std::collections::HashMap<u32, i64>,
    parts: &std::collections::HashMap<(u32, &'static str), i64>,
    active: &dyn Fn(&u32) -> bool,
) -> FrameReport {
    let mut out = FrameReport::default();
    let mut carry = 0_i64;
    for level in (0..5).rev() {
        let list = &lists[level];
        let charge = |id: &u32| {
            if active(id) {
                cost_us.get(id).copied().unwrap_or(0)
            } else {
                0
            }
        };
        let charged_us = list.iter().filter(|id| due.contains(id)).map(charge).sum();
        out.levels[level] = LevelReport {
            listed: list.len(),
            reached: list.iter().filter(|id| due.contains(id)).count(),
            budget_us: (LEVEL_BUDGET_US[level] - carry).max(0),
            charged_us,
        };
        carry += (charged_us - LEVEL_BUDGET_US[level]).max(0);
        for id in list {
            let mut own: Vec<(&'static str, i64)> = parts
                .iter()
                .filter(|((o, _), _)| o == id)
                .map(|((_, p), us)| (*p, *us))
                .collect();
            own.sort_unstable();
            out.creatures.push(CreatureReport {
                id: *id,
                level,
                reached: due.contains(id),
                charge_us: charge(id),
                parts: own,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Gives the world a fake clock for the timing, which `spend` moves on.
    fn fake_clock(w: &mut crate::world::World) -> std::sync::Arc<std::sync::atomic::AtomicI64> {
        let t = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let c = t.clone();
        w.slice.set_clock(move || c.load(std::sync::atomic::Ordering::Relaxed));
        t
    }

    /// The part of each due creature's update that costs `us` microseconds, timed as the systems time theirs.
    fn spend(w: &crate::world::World, ids: &[u32], clock: &std::sync::atomic::AtomicI64, us: i64) {
        for id in ids {
            if !w.update_skipped(*id) {
                let _t = w.slice.time(*id);
                clock.fetch_add(us, std::sync::atomic::Ordering::Relaxed);
            }
        }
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
        let clock = fake_clock(&mut w);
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
            spend(&w, &ids, &clock, 50);
        }
        assert!(
            skipped > 0,
            "nine creatures measured at 50 us do not fit one frame's 192 us"
        );
        assert!(last.len() == 9);
    }

    #[test]
    fn the_first_frame_updates_everyone_and_the_next_charges_what_was_measured() {
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let ids = creatures(&mut w, 1, 9);
        begin_frame(&mut w, 16.0, false);
        // Nothing has been measured yet: all nine are due.
        assert!(ids.iter().all(|i| !w.update_skipped(*i)));
        spend(&w, &ids, &clock, 100);
        begin_frame(&mut w, 16.0, false);
        // Each now costs 100 us: the clock reads 0 and 100 (within 192) and 200 (over): two run.
        assert_eq!(ids.iter().filter(|i| !w.update_skipped(**i)).count(), 2);
    }

    #[test]
    fn a_creature_whose_parts_were_timed_in_several_systems_is_charged_their_sum() {
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let ids = creatures(&mut w, 1, 9);
        begin_frame(&mut w, 16.0, false);
        spend(&w, &ids, &clock, 30);
        spend(&w, &ids, &clock, 30);
        begin_frame(&mut w, 16.0, false);
        // 60 us each: 0, 60, 120, 180 within 192, 240 over: four run.
        assert_eq!(ids.iter().filter(|i| !w.update_skipped(**i)).count(), 4);
    }

    #[test]
    fn a_creature_that_did_no_work_costs_nothing() {
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let ids = creatures(&mut w, 1, 9);
        begin_frame(&mut w, 16.0, false);
        spend(&w, &ids, &clock, 0);
        begin_frame(&mut w, 16.0, false);
        assert!(ids.iter().all(|i| !w.update_skipped(*i)));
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

    /// The `ObjectTimer` is the world time since the creature's own last update (0x006FA1D0), whatever kept the update from
    /// running: a creature that left the AI levels for a while is handed all of it at its next update; an inactive one none
    /// of its inactive time (`SetActive` sets the timer again as it is reactivated).
    #[test]
    fn time_off_the_pass_is_handed_back_but_inactive_time_is_not() {
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 2);
        let (away, asleep) = (ids[0], ids[1]);
        begin_frame(&mut w, 16.0, false);
        begin_frame(&mut w, 16.0, false);
        assert!(ids.iter().all(|i| w.update_ms(*i, 16.0) == 16.0));
        w.get_mut(away).unwrap().state.insert("ai_level", -1);
        w.get_mut(asleep).unwrap().active = false;
        for _ in 0..3 {
            begin_frame(&mut w, 16.0, false);
            assert!(w.update_skipped(away) && w.update_ms(asleep, 16.0) == 0.0);
        }
        w.get_mut(away).unwrap().state.insert("ai_level", 1);
        w.get_mut(asleep).unwrap().active = true;
        begin_frame(&mut w, 16.0, false);
        assert_eq!(w.update_ms(away, 16.0), 64.0);
        assert_eq!(w.update_ms(asleep, 16.0), 16.0);
    }

    /// `ObjectTimer::Update` (0x006FA1D0) hands out whole milliseconds of the world clock, and `UpdateMovement` (0x006BB890)
    /// truncates its dt with `ftol` (0x006BB8B9): a frame of 16.9 ms gives 16, and the fraction is not lost across frames.
    #[test]
    fn the_update_is_given_whole_milliseconds_and_keeps_the_fraction() {
        assert_eq!(ms_of(0.0169), 16.0);
        let mut w = crate::world::World::default();
        let ids = creatures(&mut w, 1, 1);
        // Frames of 16.5 ms (exact in binary): the clock reads 16.5, 33, 49.5, ...; the update is given 17, 16, 17, ...
        begin_frame(&mut w, 16.5, false);
        let given: Vec<f32> = (0..10)
            .map(|_| {
                begin_frame(&mut w, 16.5, false);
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
        let ids = creatures(&mut w, 1, 2);
        begin_frame(&mut w, 16.0, false);
        begin_frame(&mut w, 16.0, false);
        w.set_paused(true, false);
        begin_frame(&mut w, 16.0, false);
        assert!(ids.iter().all(|i| w.update_skipped(*i)));
        w.set_paused(false, false);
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

    /// The profile (`PARAGON_SLICE_PROFILE`) tells what the pass did: per level how many it reached of how many and the
    /// microseconds charged against the budget left after the levels before it; a named part is reported, not charged.
    #[test]
    fn the_profile_reports_what_the_pass_charged_and_reached() {
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        w.slice.set_profiling(true);
        let wolves = creatures(&mut w, 1, 9);
        let boss = creatures(&mut w, 4, 1);
        begin_frame(&mut w, 16.0, false);
        spend(&w, &wolves, &clock, 50);
        // The boss's update costs 3100 us, 100 over level 4's budget, all of it a search timed as a part too.
        {
            let _t = w.slice.time(boss[0]);
            let _p = w.slice.time_part(boss[0], "search");
            clock.fetch_add(3100, std::sync::atomic::Ordering::Relaxed);
        }
        begin_frame(&mut w, 16.0, false);
        let r = w.slice.report().unwrap().clone();
        assert_eq!(r.levels[4].charged_us, 3100);
        // Level 1 is left 92 of its 192 us: at 50 each two are reached.
        assert_eq!(
            (r.levels[1].listed, r.levels[1].budget_us, r.levels[1].reached),
            (9, 92, 2)
        );
        assert_eq!(r.levels[1].charged_us, 100);
        let ran = wolves.iter().filter(|i| !w.update_skipped(**i)).count();
        assert_eq!(ran, r.levels[1].reached, "the report agrees with the pass");
        let b = r.creatures.iter().find(|c| c.id == boss[0]).unwrap();
        assert_eq!(b.parts, vec![("search", 3100)]);
        // Not profiling: no part is timed and no report kept.
        w.slice.set_profiling(false);
        assert!(w.slice.time_part(boss[0], "search").is_none());
        begin_frame(&mut w, 16.0, false);
        assert!(w.slice.report().is_none());
    }

    #[test]
    fn cheap_creatures_do_not_starve_a_costly_one() {
        // Sixty creatures measured at 2 us and a wolf at 40 in level 1: the wolf is reached every frame it fits.
        let mut w = crate::world::World::default();
        let clock = fake_clock(&mut w);
        let cheap = creatures(&mut w, 1, 60);
        let wolf = creatures(&mut w, 1, 1)[0];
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
            spend(&w, &cheap, &clock, 2);
            spend(&w, &[wolf], &clock, 40);
        }
        assert!(gaps.iter().all(|g| *g <= 2), "{gaps:?}");
    }
}
