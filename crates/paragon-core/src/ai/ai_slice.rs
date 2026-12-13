//! Which creatures the world's pass updates in a frame: the AIMaster's time slice, `World_Update` (0x0064B010) with
//! `AIMaster::LevelList::NextObject` (0x0064AC10), DAOLib dev/TURN_BASED.md, "The throttle is the AIMaster's time
//! slice".
//!
//! There is one list of creatures per AI level (0 to 4; -1 is in none). The pass walks the levels 4, 3, 2, 1, 0 with
//! the budgets 3000, 1200, 480, 192 and 128 microseconds (the table at 0x00B06AFC, read in the exe). In each level the
//! first creature taken always updates; the next ones update, round-robin from a cursor kept across frames, while the
//! time spent in the level (measured by `Clock::Microseconds`) is within the level's budget, less the overruns of the
//! levels before it in the frame (the budget is cut to 0 when that leaves nothing); a level's pass ends when the list
//! wraps to its first creature. In the loading game mode (9) every creature updates once. So a creature updates every
//! frame unless its level's list does not fit the budget; the wolves of a pack (level 1) are the case: a command's
//! calls of `RequestPath` come one per update, so a search that needs three calls takes a few frames more than three.
//!
//! What the pass runs is `CCCreature::Update` (0x006BE4B0, slot 87 at +0x15c; the call at +0x64 after it is a no-op for
//! a creature): the idle twitch and ambient timers, the effects' ageing, corpse decay, perception, the threat table,
//! the approach timer, the roam check, regeneration, the melee rings' refresh, the party's update, the heartbeat, and
//! last `StepCommands` (the commands, their sub-actions, the abilities). It is given the creature's `ObjectTimer` +8
//! (`ObjectTimer::Update` 0x006FA1D0, read at 0x006BE58D): the world-clock milliseconds since the creature's own last
//! update, so a creature that skipped frames is handed all of them at its turn ([`begin_frame`],
//! [`crate::world::World::update_ms`]).
//!
//! What does not wait for the pass is `ClientAIMaster::Update` (0x0064A2D0), a loop over every object, unfiltered, each
//! frame with the frame's own `ObjectTimer`: `UpdateFade`, and slot 0x160 (`CCCreature::RefreshIsInParty` 0x006BD4D0),
//! which runs `UpdateMovement` (slot 0x110, 0x006BB890: the blocked count, the movement controller, the creature's
//! placing), the movement sounds, animation events, body tilt, look-at, the cooldowns' tick, the melee rings' centres,
//! the quickbar and the selection ring; then the `VfxManager` and the animation manager. That function has a throttle
//! of its own, [`crate::game::creature_throttle`] (`ThrottleUpdate` 0x006A5200, dt accumulated in +0xD00): a creature
//! that is not in the party and whose model is not flagged (+0xCFC clear) runs it only once 0.1 s, 0.2 s or 0.5 s of dt
//! (by the model holder's level of detail) has gathered, and is then given all of it; the global byte 0x00C021C0 that
//! enables it is 1 and nothing writes it. The host gates its movement, tilt and look-at systems per creature by it
//! (creature/update_gate.rs).
//!
//! The clock is real. `Clock::Microseconds` (0x004BFFF0) is `EngineServices::GetMicroseconds` (0x004BFF40):
//! `QueryPerformanceCounter` scaled by 1,000,000 over the frequency, as 64-bit microseconds (0 if the call fails). Per
//! level the pass reads it once at the level's start (t0), once before each creature it considers (taken only if it is
//! the level's first, or the loading mode, or `now - t0 <= budget`, so the creature about to run is not counted), and
//! once at the level's end, where `elapsed - budget(level)` (the level's full budget, not the reduced one), if not
//! negative, is added to the overrun carried to the levels after it (0x0064B0F8-0x0064B12A). The budget of a level is
//! its table entry less the carry, 0 when that is negative or zero. The creature's work between two reads is slots
//! 0x15c and 0x64 of its vtable.
//!
//! The pass is measured as the exe measures it: the host pulls the creatures one at a time ([`next_creature`]) and runs
//! each one's whole update (`crate::world_update`, then the host's command step) before asking for the next, so the
//! clock read before each creature has the updates before it in it. The rule itself is a walk over the lists against an
//! injected clock; the world's clock is [`SliceState::now_us`], the real one or a test's ([`SliceState::set_clock`]).
//!
//! What the exe does once a frame outside the spans, before the pass: `AIMaster::Update` (0x0064AF00, the events'
//! delivery, so the scripts they run) and `CCArea::RebuildCreatureTree` (0x00686C10, perception's tree); after it,
//! `CCModule::UpdateAreaList` (0x005FE200). Inside a creature's span, besides slots 0x15c and 0x64: `NextObject`'s
//! lookup and the AIMaster's script context reset (0x0064B10D-0x0064B135), a few stores. `PARAGON_SLICE_PROFILE` makes
//! the pass keep a [`FrameReport`] ([`SliceState::set_profiling`]).

mod pass;
mod profile;
#[cfg(test)]
mod tests;
mod timing;
mod walk;

pub use paragon_math::time::{MS_PER_SECOND, SECONDS_PER_MS, ms_of, secs_of_ms};
pub use pass::{begin_frame, next_creature, run_pass};
pub use profile::{CreatureReport, FrameReport, LevelReport, TimedPart};
pub use timing::get_microseconds;

use profile::Meter;
use walk::{AiSlice, Walk};

/// The budget of each level in microseconds, level 0 first (0x00B06AFC to 0x00B06B0C).
pub const LEVEL_BUDGET_US: [i64; 5] = [128, 192, 480, 1200, 3000];

/// The number of AI levels: the budget table's entries (0x00B06AFC to 0x00B06B0C), the pass starting at the last.
const LEVELS: usize = LEVEL_BUDGET_US.len();

/// CCObject's slice clock (+0x2B8), initialized at the first timer read.
/// Effect aging uses the separate timer in Activity.
#[derive(bevy_ecs::component::Component)]
#[component(storage = "SparseSet")]
pub(crate) struct ObjectSliceTimer {
    last_update_ms: f64,
}

/// What the world keeps of the time slice between frames: the AIMaster's level lists in the order the creatures joined
/// them, the cursors, the pass under way, and the time granted to each object it has run.
///
/// Not yet run (`due` is `None`: a headless world, a test) every creature updates, with the frame's time.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct SliceState {
    slice: AiSlice,
    /// `AIMaster` +0x14 x level: the creatures of each level, appended as they join (`LevelList::AddUnique` 0x0064B2B0
    /// is a `push_back`; `Remove` 0x0064B210 erases, keeping the order of the rest).
    lists: [Vec<u32>; LEVELS],
    /// The creatures the pass has taken this frame so far (the one whose turn it is among them).
    due: Option<std::collections::HashSet<u32>>,
    /// This frame's walk of the levels, while the pass is under way.
    walk: Option<Walk>,
    /// The creature whose update is running and the clock as it began, for the profile's charge.
    running: Option<(u32, usize, i64)>,
    /// The world clock in milliseconds as the frames have moved it ([`begin_frame`]'s `frame_ms` summed):
    /// `EC::WorldTimer`'s reading, whole milliseconds of which `ObjectTimer::Update` (0x006FA1D0) takes.
    clock_ms: f64,
    /// `ObjectTimer` +8 of the creatures updated this frame: the milliseconds since each one's last update.
    dt_ms: std::collections::HashMap<u32, f32>,
    /// The profile's named parts and the slice's clock.
    meter: Meter,
    /// The creatures whose byte +0xCFC is set (`CCCreature::UpdateByte0xCFC` 0x006A42E0), as the host last made them
    /// ([`SliceState::set_flagged`]); `None` before it has (a headless world, a test): every creature is taken as
    /// flagged.
    flagged: Option<std::collections::HashSet<u32>>,
    /// The pass's profile, made only while profiling ([`SliceState::set_profiling`]).
    report: Option<FrameReport>,
    /// The creatures the pass has run this frame, in the order it ran them: level 4 to 0, each level round-robin from
    /// its cursor (`World_Update` 0x0064B010).
    order: Vec<u32>,
    /// This frame's client pass (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160 behind `ThrottleUpdate` 0x006A5200),
    /// as the host's gate made it ([`SliceState::set_client_pass`]): the seconds each creature's slot 0x160 runs with,
    /// `None` for a throttled or unlisted one. A creature the host has no gate for runs with the frame's time while
    /// listed. `None` before the host has said (a headless world, a test).
    client: Option<std::collections::HashMap<u32, Option<f32>>>,
}

impl crate::world::World {
    /// The AIMaster's time slice ([`SliceState`]), a resource of the rules' world: which creatures the world pass
    /// updates this frame and the time each is given.
    pub fn slice(&self) -> &SliceState {
        self.ecs().resource::<SliceState>()
    }

    /// [`Self::slice`], to change it.
    #[cfg(not(test))]
    pub fn slice_mut(&mut self) -> &mut SliceState {
        self.scheduler_mut()
    }

    fn scheduler_mut(&mut self) -> &mut SliceState {
        self.ecs_mut().resource_mut::<SliceState>().into_inner()
    }
}

impl SliceState {
    /// Whether the creature's update has run or is running this frame (the pass has taken it, or no pass has been
    /// made).
    pub fn due(&self, id: u32) -> bool {
        self.due.as_ref().is_none_or(|d| d.contains(&id))
    }

    /// The host's answer for `UpdateByte0xCFC` this frame: the creatures whose model is flagged
    /// (`crate::game::creature_throttle::flagged`).
    pub fn set_flagged(&mut self, ids: impl IntoIterator<Item = u32>) {
        let flagged = self.flagged.get_or_insert_with(Default::default);
        flagged.clear();
        flagged.extend(ids);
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

    /// The host's client pass of this frame: each gated creature's slot-0x160 seconds, `None` where throttled or
    /// unlisted.
    pub fn set_client_pass(&mut self, pass: impl IntoIterator<Item = (u32, Option<f32>)>) {
        let client = self.client.get_or_insert_with(Default::default);
        client.clear();
        client.extend(pass);
    }

    /// The seconds the creature's slot 0x160 runs with this frame, if it runs: the host's answer, else the frame's for
    /// a `listed` creature (none for an unlisted one, `ClientAIMaster` walking only its list).
    pub fn client_secs(&self, id: u32, listed: bool, frame_secs: f32) -> Option<f32> {
        match self.client.as_ref().and_then(|c| c.get(&id)) {
            Some(dt) => *dt,
            None => listed.then_some(frame_secs),
        }
    }

    /// Whether a pass has been made: the host runs the world's frame (a headless world, a test, has none).
    pub fn has_pass(&self) -> bool {
        self.due.is_some()
    }

    /// An object given another id (`World::rekey`): its place in its list is the new id's.
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for id in self.lists.iter_mut().flatten() {
            if *id == old {
                *id = new;
            }
        }
    }

    /// An object's level changed (`AIMaster::SetAILevel` 0x0064B400): erased from the list of `from`
    /// (`LevelList::Remove` 0x0064B210: `VectorRemoveValue`, the rest keeping their order, the cursor +0x10 not moved)
    /// and appended to that of `to` (`LevelList::AddUnique` 0x0064B2B0: `push_back` where it is not already listed). A
    /// level outside 0..=4 is in no list.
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
