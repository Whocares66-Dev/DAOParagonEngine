use super::STANDARD;

/// `GameMode::UpdateIdleCursor` (0x00694880), the cursor of a conversation, a cutscene and a movie (their slot 0x70 is
/// `GameModeDialog`'s 0x0068CD50): "standard" on each frame the pointer is not where it was, "hidden_cursor" each frame
/// once it has not moved for over 3 s, set directly, not through the interface's default. Each mode's own (+0x74..+0x7C
/// of its GameMode), seeded by every enter (`GameMode::Enter` 0x00694AE0: +0x74 the 3.0 at 0x00B0EB34, 0x00694BE0;
/// +0x78 and +0x7C the pointer, `Input::AxisPair` of input 0x2B, 0x00694C02 and 0x00694C08): idle for the 3 s already
/// and the pointer where it is, so a still pointer is hidden on the mode's first frame (the still path, 0x0069490E,
/// over 3.0). The host seeds it ([`Self::enter`]) on each switch into a mode as it is published
/// (`GameMode::has_enter`).
#[derive(Default)]
pub struct Idle {
    at: Option<(i32, i32)>,
    still: f32,
}

/// The seconds a still pointer is shown for (the float 3.0 at 0x00B0EB34): `UpdateIdleCursor` (0x00694880) hides it
/// once the idle time is over this (the compare at 0x00694920), and `GameMode::Enter` (0x00694AE0) seeds the idle time
/// with it (loaded at 0x00694BD6, stored at 0x00694BE0).
pub const IDLE_HIDE_TIME: f32 = 3.0;

impl Idle {
    /// The state `GameMode::Enter` (0x00694AE0) leaves, `at` the pointer then.
    pub fn enter(&mut self, at: (i32, i32)) {
        *self = Self {
            at: Some(at),
            still: IDLE_HIDE_TIME,
        };
    }

    pub fn step(&mut self, at: (i32, i32), dt: f32) -> Option<&'static str> {
        let moved = self.at != Some(at);
        self.at = Some(at);
        if moved {
            self.still = 0.0;
            return Some(STANDARD);
        }
        self.still += dt;
        (self.still > IDLE_HIDE_TIME).then_some("hidden_cursor")
    }
}

#[cfg(test)]
mod tests;
