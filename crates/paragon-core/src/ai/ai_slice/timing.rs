//! The slice clock and each creature's ObjectTimer grants.

use super::{ObjectSliceTimer, SliceState, secs_of_ms};
use crate::world::World;
use bevy_ecs::entity::Entity;

/// `std::time::Instant` in microseconds since the first reading: a high-resolution monotonic clock, as
/// `QueryPerformanceCounter` is.
pub(super) fn real_clock() -> i64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    i64::try_from(EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros()).unwrap_or(i64::MAX)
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
const US_PER_SECOND: i128 = 1_000_000;

impl SliceState {
    /// The milliseconds a creature's update this frame is given: its `ObjectTimer`'s +8, the time since its last update
    /// (0 for a creature not updated this frame). `frame_ms` is what a world with no pass gives: the frame's.
    pub fn update_ms(&self, id: u32, frame_ms: f32) -> f32 {
        self.granted_ms(id).unwrap_or(frame_ms)
    }

    /// A creature's update run out of the pass's order ([`crate::frame::UpdateRun::owed`]) is given `ms`, what its
    /// `ObjectTimer` read where the update was called: due, with that time, until [`SliceState::end_out_of_turn`].
    pub(crate) fn begin_out_of_turn(&mut self, id: u32, ms: f32) {
        self.due.get_or_insert_with(Default::default).insert(id);
        self.dt_ms.insert(id, ms);
    }

    /// The update out of the pass's order is over: the creature is as the pass has it, not yet taken this frame (the
    /// owed updates run before the levels' walk).
    pub(crate) fn end_out_of_turn(&mut self, id: u32) {
        if let Some(due) = self.due.as_mut() {
            due.remove(&id);
        }
        self.dt_ms.remove(&id);
    }

    /// [`SliceState::update_ms`] in seconds ([`secs_of_ms`]), the frame's when no pass has been made.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        self.granted_ms(id).map_or(frame_secs, secs_of_ms)
    }

    fn granted_ms(&self, id: u32) -> Option<f32> {
        self.has_pass().then(|| self.dt_ms.get(&id).copied().unwrap_or(0.0))
    }
}

impl World {
    /// `ObjectTimer::Update` (0x006FA1D0) out of the creature's own update, as `Conversation::ReleaseLookAt`
    /// (0x007F2800) calls it at 0x007F2B0B on the creature's timer (+0x2B8): the timer is set to the world clock now
    /// (its first branch sets it the same way), so the creature's next update counts from here and is not handed the
    /// time it was held. That next update calls `ObjectTimer::Update` itself (0x006BE58D), which writes +8 again, and
    /// only then loads +8 (0x006BE59A): the value written here is overwritten first, so this frame's grant is left as
    /// it is.
    ///
    /// Answers what it writes to +8, the whole milliseconds since the timer was last set (`SubtractTimes` 0x00A35ED0 at
    /// 0x006FA240), which the creature's update out of the pass reads (0x006BE59A,
    /// [`crate::world_update::update_out_of_turn`](crate::frame::update_out_of_turn)); 0 for a timer not yet set, whose
    /// first branch writes no +8 (0x006FA211). Only the milliseconds of `SubtractTimes`' (day, ms) difference are kept
    /// (+8 takes its `outMs` alone, 0x006FA252): whole world-timer days ([`crate::world::state::timer::DAY_MS`]) apart
    /// drop out, as [`crate::world::state::timer::ObjectTimer::update`] has them. The world clock here never runs back,
    /// so its earlier-time answer (-2) is not reached.
    pub fn object_timer_update(&mut self, id: u32) -> f32 {
        let Some(entity) = self.entity_of(id) else { return 0.0 };
        self.update_slice_timer(entity, self.slice().clock_ms)
    }

    /// The level walk has already resolved the holder and checked its active byte.
    pub(super) fn update_slice_timer(&mut self, entity: Entity, now: f64) -> f32 {
        let ecs = self.ecs_mut();
        let Some(mut timer) = ecs.get_mut::<ObjectSliceTimer>(entity) else {
            ecs.entity_mut(entity).insert(ObjectSliceTimer { last_update_ms: now });
            return 0.0;
        };
        let last = std::mem::replace(&mut timer.last_update_ms, now);
        (now.floor() - last.floor()).rem_euclid(crate::world::state::timer::DAY_MS as f64) as f32
    }
}
