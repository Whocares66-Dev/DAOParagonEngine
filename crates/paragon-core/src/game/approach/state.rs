use crate::game::commands::CommandData;
use crate::math::Vec2;

/// `COMMAND_FAILED_TIMEOUT`.
pub const TIMEOUT: i32 = -10;

/// An approach's timeout (`COMMAND_FAILED_TIMEOUT`, -10), only where the command carries one in its float 5 (DAOLib
/// dev/TURN_BASED.md, "What ends an approach otherwise": `WR_AddCommand` gives the AI's commands 10 s, 5 s or 1 s and
/// followers' none; counted from the approach's first run, the creature's +0xCEC). With none, nothing but the standing
/// counter (-4) and the ring (-5) end it. Seen in play: the AI's attacks and abilities ending -10 after 1.00 s.
pub(crate) fn approach_timeout(command: &CommandData) -> Option<f32> {
    command.floats.get(5).copied().filter(|t| *t > 0.0)
}

/// A walk's band: its goal (vector 1) and float 2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub goal: Vec2,
    pub float2: f32,
}

impl Band {
    /// The band of a walk to `goal` whose floats 0 and 1 are `most` and `least`: float 2 = max(most - least, 0)
    /// (0x007A99E5, 0x007AA2B5: the difference kept only where it is not below 0).
    pub fn ranged(goal: Vec2, most: f32, least: f32) -> Self {
        let (most, least) = clamp_range(most, least);
        Self::from_clamped_range(goal, most, least)
    }

    fn from_clamped_range(goal: Vec2, most: f32, least: f32) -> Self {
        let width = most - least;
        Self {
            goal,
            float2: if width >= 0.0 { width } else { 0.0 },
        }
    }

    /// Whether `here` is in it (WithinBand 0x007A3090 with least 0): the walk's one end.
    pub fn holds(&self, here: Vec2) -> bool {
        crate::game::combat::melee_ring::within_band(here, self.goal, self.float2, 0.0)
    }
}

/// The move handlers' clamp of a range's floats (ClampRangeFloats 0x007A2270, called by sub-actions 14, 15 and 52): a
/// negative float 1 (the least) becomes 0, a negative float 0 (the most) becomes 0, then float 0 is raised to float 1
/// when below it. Returns (most, least).
pub fn clamp_range(most: f32, least: f32) -> (f32, f32) {
    let least = if least < 0.0 { 0.0 } else { least };
    let most = if most < 0.0 { 0.0 } else { most };
    (if most < least { least } else { most }, least)
}

/// The creature's approach countdown, as a walk's first run arms it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Approach {
    /// The creature's approach countdown in whole milliseconds (+0xCEC) and whether it runs (+0xCF0): armed by
    /// `ApproachMelee` (0x007AA6B8) and `ApproachRanged` (0x007AA322) as `ftol(float 5 x 1000)` with the flag its being
    /// above 0, counted down by `TickApproachTimer` (0x006A2D10) in the statue block of the creature's own update by
    /// its `ObjectTimer` milliseconds, and read by `ApproachTimedOut` (0x007A2210).
    pub countdown_ms: i32,
    pub ticking: bool,
}

impl Approach {
    pub fn new(seconds: f32) -> Self {
        // ApproachMelee (0x007AA6A8) and ApproachRanged (0x007AA312) truncate the 24-bit product.
        let countdown_ms = paragon_math::time::ms_of(seconds) as i32;
        Self {
            countdown_ms,
            ticking: countdown_ms > 0,
        }
    }

    /// `TickApproachTimer` (0x006A2D10), `ms` the creature's update's milliseconds: the countdown runs while its flag
    /// is set, a plain 32-bit `SUB` (0x006A2D22) that wraps rather than stops.
    pub(crate) fn tick_approach_timer(&mut self, ms: f32) {
        if self.ticking {
            self.countdown_ms = self.countdown_ms.wrapping_sub(ms as i32);
        }
    }

    /// `ApproachTimedOut` (0x007A2210; -10, [`TIMEOUT`]): for a command with a timeout (float 5 above 0) the countdown
    /// has run out, under 1 ms, which also sets the flag to whether it is still above 0 (`UpdateApproachTimeout`
    /// 0x0069F150).
    pub fn timed_out(&mut self, timeout: Option<f32>) -> bool {
        if timeout.is_none() {
            return false;
        }
        self.ticking = self.countdown_ms > 0;
        self.countdown_ms < 1
    }
}
