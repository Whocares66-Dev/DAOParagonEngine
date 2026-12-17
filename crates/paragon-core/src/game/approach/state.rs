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

/// The milliseconds in a second of the approach countdown's arm: the double at 0x00AEBC00 (1000.0), the `FMUL` at
/// 0x007AA312 (`ApproachRanged`) and 0x007AA6A8 (`ApproachMelee`).
const COUNTDOWN_MS_PER_SECOND: f64 = 1000.0;

/// The creature's approach countdown, as a walk's first run arms it.
#[derive(Clone, Copy, Default)]
pub struct Approach {
    /// When it began (the creature's clock), for the timeout.
    pub started: f32,
    /// The command's float 5 ([`approach_timeout`]).
    pub timeout: Option<f32>,
    /// The creature's approach countdown in whole milliseconds (+0xCEC) and whether it runs (+0xCF0): armed by
    /// `ApproachMelee` (0x007AA6B8) and `ApproachRanged` (0x007AA322) as `ftol(float 5 x 1000)` with the flag its being
    /// above 0, counted down by `TickApproachTimer` (0x006A2D10) in the statue block of the creature's own update by
    /// its `ObjectTimer` milliseconds, and read by `ApproachTimedOut` (0x007A2210).
    pub countdown_ms: i32,
    pub ticking: bool,
}

impl Approach {
    pub fn new(now: f32, timeout: Option<f32>) -> Self {
        // The arm: `ApproachMelee` 0x007AA560 at 0x007AA6A8 (`ApproachRanged` 0x007AA200 at 0x007AA312) multiplies
        // float 5 by the double [0x00AEBC00] (1000.0), `ftol`s it into +0xCEC and sets +0xCF0 to its being above 0,
        // only where float 5 is above 0. The product is the x87's of the float and the double, exact in an `f64` (a
        // float's 24 bits times 1000's 10), and truncated: a float 5 of 0.7 (0.69999999) is 699 ms, where the float's
        // own product would round up to 700.
        let countdown_ms = timeout.map_or(0, |t| (f64::from(t) * COUNTDOWN_MS_PER_SECOND) as i32);
        Self {
            started: now,
            timeout,
            countdown_ms,
            ticking: countdown_ms > 0,
        }
    }

    /// `TickApproachTimer` (0x006A2D10), `ms` the creature's update's milliseconds: the countdown runs while its flag
    /// is set, a plain 32-bit `SUB` (0x006A2D22) that wraps rather than stops.
    pub(crate) fn tick_approach_timer(&mut self, ms: i32) {
        if self.ticking {
            self.countdown_ms = self.countdown_ms.wrapping_sub(ms);
        }
    }

    /// The tick where the exe makes it: in the statue block of the creature's own update (`CCCreature::Update`
    /// 0x006BE4B0, the call after `UpdateThreatTable`), called where the creature's turn runs that block
    /// (`Turn::statue_block`), by the milliseconds its update is given (`ObjectTimer` +8,
    /// [`World::update_ms`](crate::world::World::update_ms),
    /// truncated to the integer the timer holds): `update_ms` is that.
    pub(crate) fn tick_in_update(&mut self, update_ms: f32) {
        self.tick_approach_timer(update_ms as i32);
    }

    /// `ApproachTimedOut` (0x007A2210; -10, [`TIMEOUT`]): for a command with a timeout (float 5 above 0) the countdown
    /// has run out, under 1 ms, which also sets the flag to whether it is still above 0 (`UpdateApproachTimeout`
    /// 0x0069F150).
    pub fn timed_out(&mut self) -> bool {
        if self.timeout.is_none() {
            return false;
        }
        self.ticking = self.countdown_ms > 0;
        self.countdown_ms < 1
    }
}
