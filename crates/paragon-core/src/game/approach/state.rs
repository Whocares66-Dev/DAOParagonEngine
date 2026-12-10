use super::goal_moved;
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

/// A ranged approach's run: where the walker and the target stand, the sub-action's floats 0 and 1, whether the target
/// is seen (true where no sight is needed) and both personal spaces.
pub struct Ranged {
    pub here: Vec2,
    pub target: Vec2,
    pub most: f32,
    pub least: f32,
    pub sight: bool,
    pub spaces: f32,
    /// The stop clip's travel still to come ([`goal_moved`]'s `stop_left`).
    pub stop_left: f32,
}

/// The milliseconds in a second of the approach countdown's arm: the double at 0x00AEBC00 (1000.0), the `FMUL` at
/// 0x007AA312 (`ApproachRanged`) and 0x007AA6A8 (`ApproachMelee`).
const COUNTDOWN_MS_PER_SECOND: f64 = 1000.0;

/// An approach under way.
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
    /// Where the approach is walking to (its place on the target's melee ring when the path was found).
    pub goal: Option<Vec2>,
    /// A ranged approach's band (sub-action 15, 0x007AA200): vector 1, the goal SetApproachGoal 0x007A6CA0 chose (the
    /// target's place with the least distance toward the walker, made safe: `move_update::plain_goal`), and float 2,
    /// written at the first run as the most less the least distance and after that only by the sight's cut, never by a
    /// re-goal.
    pub band: Option<Band>,
    /// The target's place when the goal was last chosen (vector 3, 0x007AA2C4 and 0x007AA3F5): the re-goal test
    /// (ApproachGoalMoved 0x007A50F0) measures the target against it, not the goal.
    pub seen: Vec2,
    /// A melee or ranged approach's first run is over (the sub-action's flag 0): ApproachMelee's slot 33 test is asked
    /// at the first run only, for a creature (0x007AA893).
    pub begun: bool,
    /// The goal was chosen again this update (SetApproachGoal sets flag 3 0x007A6D82): the path is searched again.
    pub regoaled: bool,
    /// A path search under way, answering 4 or a path not yet done (RequestPath 0x0073EA80 called once an update by the
    /// move update while flag 4 is set): the goal it keeps (new ends only when the walker is idle) and the calls it has
    /// had.
    pub search: Option<(Vec2, usize)>,
    /// The search under way has given the walker its path, which its later calls make longer.
    pub growing: bool,
    /// How long the walker has stood (the approach's counter).
    pub stall: crate::game::combat::melee_ring::Stall,
    /// The creature-in-the-way reaction's last answer, for the trace.
    pub blocked_seen: Option<crate::ai::in_way::Blocked>,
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
            ..Self::default()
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

    /// Flag 3 of the update: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged
    /// approach's and a moved target's), taken (cleared) as the update's search block takes it; else whether the goal
    /// has moved ([`goal_moved`]) from where the walk was last sent (vector 3: the goal of a search under way, else of
    /// the path walked; none yet on the first run). `stop_left` is [`goal_moved`]'s.
    pub(crate) fn goal_chosen(&mut self, here: Vec2, goal: Vec2, stop_left: f32) -> bool {
        let sent = self.sent_goal();
        std::mem::take(&mut self.regoaled) || goal_moved(sent, here, goal, stop_left)
    }

    /// Pre-walk phase of `ApproachRanged` (0x007AA200) and `MoveToLocation` (0x007A99B0), before `MoveUpdate`:
    /// - On the first run, answers `true` at once with no goal chosen when `here` is already within the clamped band
    ///   `[least, most]` of `target` with `sight` (0x007AA47B, 0x007A9B53..0x007A9B66).
    /// - Otherwise chooses the goal (`regoal`, `SetApproachGoal` 0x007A6CA0) and sets `float2 = most - least`.
    /// - On a later run, chooses the goal again when `target` moved from `self.seen` (`ApproachGoalMoved` 0x007A50F0),
    ///   keeping `float2`.
    pub(crate) fn ranged_prepare(&mut self, run: &Ranged, regoal: impl FnOnce() -> Vec2) -> bool {
        if let Some(band) = &mut self.band {
            if goal_moved(Some(self.seen), run.here, run.target, run.stop_left) {
                band.goal = regoal();
                self.seen = run.target;
                self.regoaled = true;
            }
            false
        } else {
            let (most, least) = clamp_range(run.most, run.least);
            if run.sight && crate::game::combat::melee_ring::within_band(run.here, run.target, most, least) {
                return true;
            }
            self.seen = run.target;
            self.regoaled = true;
            self.band = Some(Band::from_clamped_range(regoal(), most, least));
            false
        }
    }

    /// Post-walk band and sight check of `MoveUpdate` (0x007A9130, 0x007A973E..0x007A976E): runs after `RequestPath`
    /// succeeds. Answers `true` when arrived in the band with `sight`, or when a sight cut would reach `spaces` (the
    /// `-6` turned into `1` by `flags & 4`).
    pub(crate) fn ranged_check(&mut self, here: Vec2, sight: bool, spaces: f32) -> bool {
        let Some(band) = &mut self.band else {
            return true;
        };
        let (arrived, float2, gave_up) =
            crate::game::combat::attack::reach::ranged_run(band.holds(here), sight, band.float2, spaces);
        band.float2 = float2;
        arrived || gave_up
    }

    /// A ranged approach's run combining [`Self::ranged_prepare`] and [`Self::ranged_check`].
    pub(crate) fn ranged_over(&mut self, run: Ranged, regoal: impl FnOnce() -> Vec2) -> bool {
        self.ranged_prepare(&run, regoal) || self.ranged_check(run.here, run.sight, run.spaces)
    }

    /// A melee approach's vector 1 as this run of `ApproachMelee` (0x007AA560) leaves it, toward a creature: the ring
    /// place asked this run (vector 0) where the goal is chosen (the first run's `SetVector(1)`, and a later run's
    /// where `ApproachGoalMoved` 0x007A50F0 finds vector 0 moved from vector 3, which a creature's approach keeps equal
    /// to vector 1: [`goal_moved`]), else the goal the walk was sent to (a search's under way, or the path's). The move
    /// update's arrival is the band about it (`WithinBand(position, vector 1, float 2)`, 0x007A9130), not about the
    /// place asked this run: a place that has drifted by no more than the band's slack moves no goal, and the walker
    /// stopped within its stop radius of the goal has arrived.
    pub(crate) fn melee_goal(&self, here: Vec2, place: Vec2, stop_left: f32) -> Vec2 {
        match self.sent_goal() {
            Some(sent) if !goal_moved(Some(sent), here, place, stop_left) => sent,
            _ => place,
        }
    }

    fn sent_goal(&self) -> Option<Vec2> {
        self.search.map(|(goal, _)| goal).or(self.goal)
    }

    /// Where the walk goes: vector 1, once [`Approach::ranged_over`] has chosen it.
    pub(crate) fn band_goal(&self) -> Option<Vec2> {
        self.band.map(|b| b.goal)
    }
}
