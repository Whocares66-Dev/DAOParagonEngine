//! An approach's rules as plain data: the walk a command makes to where it is done from. An attack (sub-actions 4 and 15,
//! `Commands::AttackStep` 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same move
//! update (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach otherwise"), so they
//! share this one state: the command's timeout, the goal it walks to, a ranged approach's band, a path search under way and the
//! standing counter. Positions are `[x, y]` in the game's own space; the app (`paragon`, scripting/approach.rs) reads its
//! components, calls these, and walks the path.
//!
//! The move update's rules (`CSSubActionHandler::MoveUpdate` 0x007A9130, with the approach sub-actions 14, 15 and 4 that call
//! it: MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200, ApproachMelee 0x007AA560), one model for every walk a command
//! asks of a creature.
//!
//! A walk ends in one place only: after the controller's update each frame, `WithinBand(position, vector 1, float 2, 0)`
//! (0x007A964C), the flat distance at most float 2 + 0.05, and then `StopMovement(true)` (0x006A9430) and the answer 1,
//! whatever the path or the speed (0x007A9770). Vector 1 is the goal SetApproachGoal 0x007A6CA0 chose, not the target; float 2
//! is set once, to `most - least` (floats 0 and 1 after ClampRangeFloats 0x007A2270) at the first run of 14 and 15, to 0
//! at that of 4. A walk that ends outside the band stands, and the standing counter fails it with -4 ([`crate::Stall`]).
//! The sub-actions do not cut the path: they walk toward the goal and the band stops them.

use crate::CommandData;
use crate::world::{ObjectType, World};

/// `COMMAND_FAILED_TIMEOUT`.
pub const TIMEOUT: i32 = -10;

/// How far the target may move from where the approach was walking before a new path is found.
const REPATH: f32 = 0.5;
/// A melee approach is found again when its place has moved: by any amount while the place is within
/// this far of the walker, else by more than `PLACE_FAR_MOVE` (the exe's `0x007A50F0`, floats
/// `0x00C0F6BC` and `0x00C0F6C0`; DAOLib dev/TURN_BASED.md, "An approach"). The 0.05 m of "any amount" is
/// ours, against the floating point's noise.
const PLACE_NEAR: f32 = 4.0;
const PLACE_FAR_MOVE: f32 = 1.5;
const PLACE_NOISE: f32 = 0.05;

/// Whether the approach's standing limit is the one second (`Stall::stood`'s `quick`): the combat data's first dword, the
/// combat state (`CCCreature::SetCombatState` 0x006AE0A0 stores it there), and the byte at +0xCFC both set, else doubled
/// (`0x007A9130`, `0x007A9812`-`0x007A9830`). The byte (`CCCreature::UpdateByte0xCFC` `0x006A42E0`, read whole) is
/// cleared; then, the creature's model object (`0x006958D0`: the `+0x70` holder's slot `0x60`, its `[+0x18]+4`) being
/// non-null (else it stays clear and nothing more is asked), it is set when that object's flag word has bit 0x20 (slot
/// `0xA4`, `0x0054F850` on GraphicsStructures::Object's +8 vtable: Object+0x260), or the `CAppearance` (`+0x7B0`) has
/// apr_base row 14 (`+0x58`: Wisp), or the visual effect whose id is at `+0xA08` (the selection ring `0x006A5F90` places,
/// `vfx_base` 30002 and up, from `0x006AAC50`) has that bit. The byte also lets the creature skip the update throttle
/// (`0x006A5200`). That bit 0x20 is the model drawn (as an emitter's `UpdateOnlyWhenVisible` reads it, DAOLib
/// dev/EFFECTS.md) is inferred; every creature here is taken as drawn, so the byte is set and the combat state decides.
pub fn fighting(world: &World, object: u32) -> bool {
    world
        .get(object)
        .and_then(|o| o.state.get("combat_state"))
        .is_some_and(|s| *s != 0)
}

/// Whether the path to `goal` is to be found again for a goal now at `now`.
pub fn goal_moved(goal: Option<[f32; 2]>, here: [f32; 2], now: [f32; 2], melee: bool) -> bool {
    let Some(goal) = goal else {
        return true;
    };
    let moved = flat(goal, now);
    if !melee {
        moved > REPATH
    } else if flat(here, now) < PLACE_NEAR {
        moved > PLACE_NOISE
    } else {
        moved > PLACE_FAR_MOVE
    }
}

fn flat(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    (dx * dx + dy * dy).sqrt()
}

/// An approach's timeout (`COMMAND_FAILED_TIMEOUT`, -10), only where the command carries one in its float 5 (DAOLib
/// dev/TURN_BASED.md, "What ends an approach otherwise": `WR_AddCommand` gives the AI's commands 10 s, 5 s or 1 s and
/// followers' none; counted from the approach's first run, the creature's +0xCEC). With none, nothing but the standing
/// counter (-4) and the ring (-5) end it. Seen in play: the AI's attacks and abilities ending -10 after 1.00 s.
pub fn approach_timeout(command: &CommandData) -> Option<f32> {
    command.floats.get(5).copied().filter(|t| *t > 0.0)
}

/// A walk's band: its goal (vector 1) and float 2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub goal: [f32; 2],
    pub float2: f32,
}

impl Band {
    /// The band of a walk to `goal` whose floats 0 and 1 are `most` and `least`: float 2 = max(most - least, 0)
    /// (0x007A99E5, 0x007AA2B5: the difference kept only where it is not below 0).
    pub fn ranged(goal: [f32; 2], most: f32, least: f32) -> Self {
        let (most, least) = clamp_range(most, least);
        Self {
            goal,
            float2: if most - least >= 0.0 { most - least } else { 0.0 },
        }
    }

    /// Whether `here` is in it (WithinBand 0x007A3090 with least 0): the walk's one end.
    pub fn holds(&self, here: [f32; 2]) -> bool {
        crate::within_band(here, self.goal, self.float2, 0.0)
    }
}

/// The move handlers' clamp of a range's floats (ClampRangeFloats 0x007A2270, called by sub-actions 14, 15 and 52): a
/// negative float 1 (the least) becomes 0, a negative float 0 (the most) becomes 0, then float 0 is raised to float 1 when
/// below it. Returns (most, least).
pub fn clamp_range(most: f32, least: f32) -> (f32, f32) {
    let least = if least < 0.0 { 0.0 } else { least };
    let most = if most < 0.0 { 0.0 } else { most };
    (if most < least { least } else { most }, least)
}

/// ApproachTargetValid (0x007A59C0) answering false for an existing target: dead and not allowed (flag 13), or the creature
/// itself with no away distance (float 4). The exe tests it on every update of the approach.
pub fn target_gone(dead: bool, allow_dead: bool, itself: bool, away: f32) -> bool {
    (dead && !allow_dead) || (itself && away == 0.0)
}

/// Slot 33's arrival of a use (0x0074D0A0, the later runs of ApproachMelee 0x007AA893): within 1.0 of the placeable's centre,
/// or no farther from it than the spot is. Only a placeable that is no door asks it on a later run (the object's byte
/// +0x638 is not 1); a door's walk ends by the band alone. The door is taken from the object's `base_type` state where the
/// host gives one (INFERRED).
pub fn use_arrived(world: &World, target: u32, here: [f32; 2], spot: [f32; 2]) -> bool {
    let Some(o) = world.get(target) else { return false };
    if o.state.get("base_type").copied() == Some(1) {
        return false;
    }
    let centre = [o.position[0], o.position[1]];
    flat(here, centre) <= 1.0 || flat(here, centre) <= flat(spot, centre)
}

/// Whether ApproachMelee asks slot 33 (InMeleeReach, 0x006A3D00) of the walker on this run (0x007AA200..0x007AA8A0): at the first
/// run for any target; on a later run only for a target that is no creature and whose +0x24 object's byte +0x638 is not 1
/// (the placeable that is no door, as [`use_arrived`]); a creature's later runs end by the band of its ring place alone.
pub fn reach_asked(world: &World, begun: bool, target: u32) -> bool {
    !begun
        || world
            .get(target)
            .is_some_and(|o| o.kind != ObjectType::Creature && o.state.get("base_type").copied() != Some(1))
}

/// A ranged approach's run: where the walker and the target stand, the sub-action's floats 0 and 1, whether the target is
/// seen (true where no sight is needed) and both personal spaces.
pub struct Ranged {
    pub here: [f32; 2],
    pub target: [f32; 2],
    pub most: f32,
    pub least: f32,
    pub sight: bool,
    pub spaces: f32,
}

/// An approach under way.
#[derive(Clone, Copy, Default)]
pub struct Approach {
    /// When it began (the creature's clock), for the timeout.
    pub started: f32,
    /// The command's float 5 ([`approach_timeout`]).
    pub timeout: Option<f32>,
    /// Where the approach is walking to (its place on the target's melee ring when the path was found).
    pub goal: Option<[f32; 2]>,
    /// A ranged approach's band (sub-action 15, 0x007AA200): vector 1, the goal SetApproachGoal 0x007A6CA0 chose (the target's
    /// place with the least distance toward the walker, made safe: `move_update::plain_goal`), and float 2, written at the first
    /// run as the most less the least distance and after that only by the sight's cut, never by a re-goal.
    pub band: Option<Band>,
    /// The target's place when the goal was last chosen (vector 3, 0x007AA2C4 and 0x007AA3F5): the re-goal test
    /// (ApproachGoalMoved 0x007A50F0) measures the target against it, not the goal.
    pub seen: [f32; 2],
    /// A melee or ranged approach's first run is over (the sub-action's flag 0): ApproachMelee's slot 33 test is asked at the
    /// first run only, for a creature (0x007AA893).
    pub begun: bool,
    /// The goal was chosen again this update (SetApproachGoal sets flag 3 0x007A6D82): the path is searched again.
    pub regoaled: bool,
    /// A path search still answering 4 (RequestPath 0x0073EA80 called once an update by the move update): the goal it keeps (new
    /// ends only when the walker is idle) and the calls it has had.
    pub search: Option<([f32; 2], usize)>,
    /// How long the walker has stood (the approach's counter).
    pub stall: crate::Stall,
    /// The creature-in-the-way reaction's last answer, for the trace.
    pub blocked_seen: Option<crate::in_way::Blocked>,
}

impl Approach {
    pub fn new(now: f32, timeout: Option<f32>) -> Self {
        Self {
            started: now,
            timeout,
            ..Self::default()
        }
    }

    /// Whether the command's timeout has run out at `now` (-10, [`TIMEOUT`]).
    pub fn timed_out(&self, now: f32) -> bool {
        self.timeout.is_some_and(|t| now - self.started > t)
    }

    /// Flag 3 of the update: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's
    /// and a moved target's), taken (cleared) as the update's search block takes it; else whether the goal has moved
    /// ([`goal_moved`], `melee` its kind of goal).
    pub fn goal_chosen(&mut self, here: [f32; 2], goal: [f32; 2], melee: bool) -> bool {
        std::mem::take(&mut self.regoaled) || goal_moved(self.goal, here, goal, melee)
    }

    /// A ranged approach's run before its walk (sub-action 15, 0x007AA200, then the band of the move update 0x007A9130): says
    /// whether it is over, arrived or given up for want of a sight (the flags' bit 4 turns the -6 into 1, 0x007A973E..0x007A976E;
    /// DAOLib dev/ABILITIES.md). `most` and `least` are floats 0 and 1, `spaces` both personal spaces (the cut's floor).
    /// The first run tests the target's own band, distance `least` to `most` with a sight, and answers 1 at once (0x007AA47B);
    /// else it chooses the goal (`regoal`, once) and float 2 = most - least. A later run chooses the goal again where the
    /// target has moved from where it was chosen (ApproachGoalMoved 0x007A50F0), keeping float 2. The band test is about the
    /// goal, not the target.
    pub fn ranged_over(&mut self, run: Ranged, regoal: impl FnOnce() -> [f32; 2]) -> bool {
        let Ranged {
            here,
            target,
            most,
            least,
            sight,
            spaces,
        } = run;
        let mut band = match self.band {
            Some(mut band) => {
                if goal_moved(Some(self.seen), here, target, false) {
                    band.goal = regoal();
                    self.seen = target;
                    self.regoaled = true;
                }
                band
            }
            None => {
                let (most, least) = clamp_range(most, least);
                if sight && crate::within_band(here, target, most, least) {
                    return true;
                }
                self.seen = target;
                self.regoaled = true;
                Band::ranged(regoal(), most, least)
            }
        };
        let (arrived, float2, gave_up) = crate::ranged_run(band.holds(here), sight, band.float2, spaces);
        band.float2 = float2;
        self.band = Some(band);
        arrived || gave_up
    }

    /// Where the walk goes: vector 1, once [`Approach::ranged_over`] has chosen it.
    pub fn band_goal(&self) -> Option<[f32; 2]> {
        self.band.map(|b| b.goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_floats_are_clamped_as_the_exe_does() {
        assert_eq!(clamp_range(-1.0, -2.0), (0.0, 0.0));
        assert_eq!(clamp_range(2.0, -1.0), (2.0, 0.0));
        // Float 0 is raised to float 1, not float 1 lowered.
        assert_eq!(clamp_range(1.0, 3.0), (3.0, 3.0));
        assert_eq!(clamp_range(-5.0, 1.5), (1.5, 1.5));
    }

    #[test]
    fn an_approach_target_is_valid_unless_dead_or_oneself() {
        assert!(target_gone(true, false, false, 0.0));
        assert!(!target_gone(true, true, false, 0.0));
        assert!(target_gone(false, false, true, 0.0));
        assert!(!target_gone(false, false, true, 3.0));
    }

    #[test]
    fn the_band_is_float_two_and_five_centimetres_about_the_goal() {
        let band = Band::ranged([10.0, 0.0], 0.1, 0.0);
        assert!((band.float2 - 0.1).abs() < 1e-6);
        assert!(band.holds([10.14, 0.0]));
        assert!(!band.holds([10.16, 0.0]));
        // Float 2 is the difference of the floats, and 0 where float 1 is the greater (raised, so 0).
        assert!((Band::ranged([0.0; 2], 5.0, 2.0).float2 - 3.0).abs() < 1e-6);
        assert_eq!(Band::ranged([0.0; 2], 1.0, 3.0).float2, 0.0);
        assert!(Band::ranged([0.0; 2], 0.0, 0.0).holds([0.05, 0.0]));
    }

    fn run(here: f32, target: f32, sight: bool) -> Ranged {
        Ranged {
            here: [here, 0.0],
            target: [target, 0.0],
            most: 10.0,
            least: 1.0,
            sight,
            spaces: 1.0,
        }
    }

    #[test]
    fn a_ranged_approach_ends_in_the_band_about_its_goal_not_the_target() {
        let mut approach = Approach::default();
        // The goal is 1 m (the least) from the target toward the walker; float 2 is 9: it stops 10 m from the target.
        assert!(!approach.ranged_over(run(30.0, 0.0, true), || [1.0, 0.0]));
        assert_eq!(approach.band_goal(), Some([1.0, 0.0]));
        assert!(!approach.ranged_over(run(10.2, 0.0, true), || unreachable!()));
        assert!(approach.ranged_over(run(10.0, 0.0, true), || unreachable!()));
    }

    #[test]
    fn a_ranged_approach_in_range_with_a_sight_answers_at_its_first_run() {
        let mut approach = Approach::default();
        assert!(approach.ranged_over(run(6.0, 0.0, true), || unreachable!()));
        // Without a sight it walks to the goal instead.
        let mut approach = Approach::default();
        assert!(!approach.ranged_over(run(6.0, 0.0, false), || [1.0, 0.0]));
    }

    #[test]
    fn a_target_that_moved_gives_a_new_goal_and_keeps_float_two() {
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || [1.0, 0.0]);
        approach.ranged_over(run(30.0, 0.2, true), || unreachable!());
        approach.ranged_over(run(30.0, 5.0, true), || [6.0, 0.0]);
        assert_eq!(approach.band_goal(), Some([6.0, 0.0]));
        assert_eq!(approach.band.map(|b| b.float2), Some(9.0));
        assert!(approach.regoaled);
    }
}
