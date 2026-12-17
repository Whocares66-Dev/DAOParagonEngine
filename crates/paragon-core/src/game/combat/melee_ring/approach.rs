use crate::game::combat::attack::reach;
use crate::game::combat::attack::reach::MELEE_REACH;
use crate::math::Vec2;
use crate::world::World;
use crate::world::game::Data;

/// `WithinBand` (`0x007A3090`, DAOLib dev/TURN_BASED.md, "Why an attacker with a ring offset is never in reach at its
/// place"): the flat distance between `a` and `b` (z ignored) lies from `least` less 0.05 (not below 0) to `most` plus
/// 0.05 (the double at `0x00AF70B0`).
///
/// The exe's arithmetic: the squared distance is summed on the x87 and stored as a float, its root stored as a float;
/// both bounds are taken against the double slack and compared unrounded, so they are kept in `f64` here (0.05 as a
/// float is a hair above the double, and a distance of exactly that float is out of a band of most 0). A NaN `least` is
/// kept, not clamped (the clamp is taken only where 0 is above it), so nothing is within it.
pub fn within_band(a: Vec2, b: Vec2, most: f32, least: f32) -> bool {
    /// The band's slack, the double at `0x00AF70B0`.
    const SLACK: f64 = 0.05;
    let (dx, dy) = (f64::from(b.x - a.x), f64::from(b.y - a.y));
    let squared = (dx * dx + dy * dy) as f32;
    let d = f64::from(f64::from(squared).sqrt() as f32);
    let low = f64::from(least) - SLACK;
    let low = if low < 0.0 { 0.0 } else { low };
    d <= f64::from(most) + SLACK && low <= d
}

/// Whether a melee approach's walk has arrived: the move update (`0x007A9130`) answers 1 by `WithinBand` of
/// the goal (vector 1: the ring place as last chosen, [`crate::game::approach::Approach::melee_goal`]), with the
/// sub-action's float 2, never set by AttackStep so 0, as `most`.
pub fn on_place(here: Vec2, place: Vec2) -> bool {
    within_band(here, place, 0.0, 0.0)
}

/// How long an approach may stand before it fails, in ms (`0x00C0F6C8`), doubled unless the creature's
/// combat data and its byte +0xCFC are both set (`quick`).
const STALL_MS: f32 = 1000.0;
/// An update at least this long does not add to the count (300 ms).
const STALL_UPDATE_MS: f32 = 300.0;
/// A step this far squared (0.0004, 2 cm) or more starts the count again (`0x007A9130`).
const STALL_STEP_SQUARED: f32 = 0.0004;

/// Improvement over the exe (PROTECTED_IMPROVEMENTS A17, `44a788122`): at high refresh rates a normal walk can cover
/// less than 2 cm a frame, which the exe's every-update compare (`MoveUpdate` 0x007A9130) counts as standing; the
/// displacement is sampled over at least one nominal 60 Hz update (whole milliseconds).
const STALL_SAMPLE_MS: f32 = 16.0;

/// The approach's standing counter (the sub-action's integer 1 and flag 8; `0x007A9130`, DAOLib dev/TURN_BASED.md).
/// Compare the controller's position with the previous sample (vector 2, 0x007A9530).
/// A step of 2 cm or more (`DistanceSquaredXY` 0.0004) arms the count (flag 8) and zeroes
/// it; a shorter one, with the count armed and the creature's AI level (`[+0x2B0]`) above 1, adds the creature's own
/// milliseconds if the update was under 300 ms, and past 1,000 ms times 1 (the combat data's first dword,
/// `[creature+0xC60]`, and the byte +0xCFC, `CCCreature::UpdateByte0xCFC` 0x006A42E0, both non-zero: `quick`, the
/// host's `fighting`) or times 2 (0x007A9812-0x007A9830) it fails the command with -4. Across short frames we
/// measure net displacement so oscillation in place still counts as standing. A search with the goal chosen (flag 3), not a re-path
/// (state 2), zeroes the count and arms it (`restart`, 0x007A9250); a search by the path's end alone (flag 4, or no
/// path yet) does neither.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stall {
    ms: f32,
    sample_ms: f32,
    armed: bool,
    previous: Option<Vec2>,
}

impl Stall {
    /// Whether the walker has already accumulated stationary stall time on the current approach.
    pub fn is_stalling(&self) -> bool {
        self.ms > 0.0
    }

    /// The update's search block ran with its goal chosen and not as a re-path: the count starts again, armed
    /// (`int 1 = 0` and `flag 8 = 1`, 0x007A9250).
    pub fn restart(&mut self) {
        self.ms = 0.0;
        self.sample_ms = 0.0;
        self.armed = true;
    }

    /// The search answered 4 (still searching): the update keeps the creature's place as the next walk part's to
    /// compare with (`SetVector(2, position)` at 0x007A9460) and returns before the walk part, counting nothing.
    pub fn placed(&mut self, here: Vec2) {
        self.previous = Some(here);
        self.sample_ms = 0.0;
    }

    /// One walk part of `ms` milliseconds with the controller's place `here`: whether it has stood too long.
    pub fn stood(&mut self, here: Vec2, ms: f32, quick: bool, ai_level: i32) -> bool {
        // No place to compare with (the first update): a step, as vector 2 holds nothing near.
        let step = self.previous.map_or(f32::INFINITY, |p| here.distance_squared(p));
        if step >= STALL_STEP_SQUARED {
            self.previous = Some(here);
            self.restart();
            return false;
        }
        self.sample_ms += ms;
        if self.sample_ms >= STALL_SAMPLE_MS {
            self.placed(here);
        }
        // The counter is skipped at AI levels 0 and 1 (0x007A97DA, DAOLib dev/PARTY.md:525): such an approach
        // never fails for standing.
        if self.armed && ai_level > 1 && ms < STALL_UPDATE_MS {
            self.ms += ms;
            return self.ms > STALL_MS * if quick { 1.0 } else { 2.0 };
        }
        false
    }
}

/// `InMeleeReach` (slot 33, `0x006A3D00`): the centres at most both personal spaces and 1.2 m
/// apart, and the attacker `WithinBand` (1.2 m, least 0) of the place in x and y alone.
pub fn in_melee_reach(world: &World, tables: &dyn Data, attacker: u32, target: u32, place: Vec2) -> bool {
    let (Some(a), Some(t)) = (world.place(attacker), world.place(target)) else {
        return false;
    };
    let (a, t) = (a.position, t.position);
    let centres = a.distance(t);
    centres <= reach::reach(world, tables, attacker, target) && within_band(a.xy(), place, MELEE_REACH, 0.0)
}
