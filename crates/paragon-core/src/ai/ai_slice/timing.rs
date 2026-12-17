//! The slice clock and each creature's ObjectTimer grants.

use super::{SliceState, secs_of_ms};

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
