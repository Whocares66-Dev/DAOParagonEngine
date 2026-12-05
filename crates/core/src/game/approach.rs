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
//! at that of 4. A walk that ends outside the band stands, and the standing counter fails it with -4 ([`crate::game::combat::melee_ring::Stall`]).
//! The sub-actions do not cut the path: they walk toward the goal and the band stops them.

use crate::game::commands::CommandData;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

pub mod away_goal;

/// `COMMAND_FAILED_TIMEOUT`.
pub const TIMEOUT: i32 = -10;

/// `ApproachGoalMoved`'s near range (`s_approachRepathNearRange`, the float at 0x00C0F6BC): a walker no farther than this from
/// where it was sent re-goals on any move of the goal ([`goal_moved`]).
const REPATH_NEAR: f32 = 4.0;
/// `ApproachGoalMoved`'s tolerance beyond the near range (`s_approachRepathFarTolerance`, 0x00C0F6C0).
const REPATH_FAR_TOLERANCE: f32 = 1.5;
/// `ApproachGoalMoved`'s floor on the walker's distance (the float at 0x00B21168): at the place itself nothing re-goals.
const REPATH_EPSILON: f32 = 1e-6;

/// Whether the approach's standing limit is the one second (`Stall::stood`'s `quick`): the combat data's first dword, the
/// combat state (`CCCreature::SetCombatState` 0x006AE0A0 stores it there), and the byte at +0xCFC both set, else doubled
/// (`0x007A9130`, `0x007A9812`-`0x007A9830`). The byte (`CCCreature::UpdateByte0xCFC` `0x006A42E0`, read whole) is
/// cleared; then, the creature's model object (0x006958D0) being non-null (else it stays clear), it is set when that object's
/// flag word has bit 0x20, or the `CAppearance` (`+0x7B0`) has apr_base row 14 (Wisp), or the selection ring's effect has that
/// bit (`crate::game::creature_throttle::flagged`). The byte also lets the creature skip the update throttle (`0x006A5200`,
/// [`crate::game::creature_throttle`]). The throttle takes the byte as the host makes it (the model drawn this frame, creature/update_gate.rs)
/// ([`crate::ai::ai_slice::SliceState::set_flagged`]).
///
/// This is the combat state's test alone: `CMP dword ptr [EAX],0` at 0x007A9397, the run speed's test (`MoveUpdate`'s `SetMoving`
/// argument, [`crate::game::performing::runs`]); the standing limit adds the byte ([`quick_stall`]), and the steering tests of
/// `GetMovementMode` and the creatures in the way are `IsInCombat` ([`is_in_combat`], the state equal to 1).
pub fn fighting(world: &World, object: u32) -> bool {
    world.creature(object).is_some_and(|o| !o.combat.state().is_out())
}

/// The approach's standing limit's `quick` (`MoveUpdate` 0x007A9812-0x007A9830): the combat state non-zero ([`fighting`]) and
/// the creature's byte +0xCFC set (`CMP byte ptr [EDI+0xCFC],0` at 0x007A9822), which the host's gate makes
/// ([`crate::ai::ai_slice::SliceState::is_flagged`]).
pub fn quick_stall(world: &World, object: u32) -> bool {
    fighting(world, object) && world.slice.is_flagged(object)
}

/// `CCCreature::IsInCombat` (0x006A2580, `[[creature+0xC60]] == 1`): the combat state equal to 1, not merely set. What
/// `GetMovementMode` (0x00745250) and the creatures-in-the-way tests (0x007A9130's walk part, `IsInCombat` at 0x006A2580) ask.
pub fn is_in_combat(world: &World, object: u32) -> bool {
    world.creature(object).is_some_and(|o| o.combat.is_in_combat())
}

/// `CSSubActionHandler::ApproachGoalMoved` (0x007A50F0, read whole), the re-goal test of `ApproachRanged` (0x007AA200, each
/// later run unless flag 5) and of `ApproachMelee` to a creature (0x007AA560, at 0x007AA90C): whether the goal now at `now`
/// (vector 0: the target's place, or the ring place given this run) has moved from `sent`, where the walk was last sent
/// (vector 3: the target's place, or the ring place, when the goal was last chosen; none yet: moved). `d` is the walker's
/// flat distance to `sent` less `stop_left`, the stop clip's travel still to come (`MovementController::StopClipTravelLeft`
/// 0x00A636B0, 0 unless a transition clip or the stop plays). At most 1e-6 nothing has moved; up to 4 m any move does (the
/// band's own 0.05 m slack, `WithinBand` 0x007A3090 with most 0); beyond, a move of more than 1.55 m. So a walker near its
/// goal re-goals on every update its target moves, and far off once each 1.55 m.
///
/// The exe's arithmetic: the differences are floats (`SUBPS`), their squares summed on the x87 and stored as a float, the root
/// stored as a float, and `stop_left` taken off it as a float; the sum is kept in `f64` here, which rounds to the same float. A
/// NaN distance moves nothing (`FCOM` unordered, `TEST AH, 0x41` at 0x007A5184).
pub fn goal_moved(sent: Option<Vec2>, here: Vec2, now: Vec2, stop_left: f32) -> bool {
    let Some(sent) = sent else {
        return true;
    };
    let (dx, dy) = (f64::from(here.x - sent.x), f64::from(here.y - sent.y));
    let squared = (dx * dx + dy * dy) as f32;
    let d = f64::from(squared).sqrt() as f32 - stop_left;
    if d.is_nan() || d <= REPATH_EPSILON {
        return false;
    }
    let tolerance = if d > REPATH_NEAR { REPATH_FAR_TOLERANCE } else { 0.0 };
    !crate::game::combat::melee_ring::within_band(sent, now, tolerance, 0.0)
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
    pub goal: Vec2,
    pub float2: f32,
}

impl Band {
    /// The band of a walk to `goal` whose floats 0 and 1 are `most` and `least`: float 2 = max(most - least, 0)
    /// (0x007A99E5, 0x007AA2B5: the difference kept only where it is not below 0).
    pub fn ranged(goal: Vec2, most: f32, least: f32) -> Self {
        let (most, least) = clamp_range(most, least);
        Self {
            goal,
            float2: if most - least >= 0.0 { most - least } else { 0.0 },
        }
    }

    /// Whether `here` is in it (WithinBand 0x007A3090 with least 0): the walk's one end.
    pub fn holds(&self, here: Vec2) -> bool {
        crate::game::combat::melee_ring::within_band(here, self.goal, self.float2, 0.0)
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

/// Part of `ApproachTargetValid`: ApproachTargetValid (0x007A59C0) answering false for an existing target: dead and not allowed (flag 13), or in another area
/// than the walker's (+0x254 differing, 0x007A59F2), or the creature itself with no away distance (float 4). The exe tests it on
/// every update of the approach.
pub fn target_gone(dead: bool, allow_dead: bool, other_area: bool, itself: bool, away: f32) -> bool {
    (dead && !allow_dead) || other_area || (itself && away == 0.0)
}

/// `ApproachTargetValid` (0x007A59C0)'s two tests that are not of the target's life, for an approach with no away
/// distance, as an attack's and an ability's are (`ApproachMelee` 0x007AA560 passes 0.0 itself; `AttackStart` 0x00742FD0
/// and `UseAbilityStart` 0x00743F50 set no float 4 on sub-action 15's data): whether the target, being there, is in
/// another area than the walker (the area ids compared at 0x007A59F2) or is the walker itself. Either ends the approach
/// with COMMAND_FAILED_TARGET_DESTROYED (-7), on whichever run finds it.
pub fn elsewhere_or_itself(world: &World, walker: u32, target: u32) -> bool {
    world.place(target).is_some_and(|t| {
        target_gone(
            false,
            false,
            Some(t.area) != world.place(walker).map(|o| o.area),
            target == walker,
            0.0,
        )
    })
}

/// `CSSubActionHandler::SetApproachGoal` (0x007A6CA0)'s branch: whether the goal is `ChooseAwayGoal`'s (0x007A5450,
/// [`crate::game::approach::away_goal::flee_goal`]) at `away` (float 4) from the target rather than `PlainApproachGoal`'s (0x007A31C0,
/// [`crate::ai::move_update::plain_goal`]) about vector 1. Any float 4 but 0 asks the away goal, a NaN too (`FUCOM` unordered,
/// `TEST AH, 0x44; JP` at 0x007A6D12). A goal found, either way, is vector 1 and sets flag 3 (0x007A6D77, 0x007A6D82); an
/// away goal not found writes neither and answers 0 (0x007A6D6C).
pub fn asks_away_goal(away: f32) -> bool {
    away != 0.0
}

/// The reach of `CCPlaceable::InMeleeReach` (slot 33, 0x0074D0A0): within this of the placeable's centre (the float 1.0 at
/// 0x00B0F268, compared at 0x0074D109).
const MELEE_REACH: f32 = 1.0;
/// The distance under which the walker is on the spot (the float at 0x00B1BC9C, 1e-6, compared at 0x0074D183).
const ON_SPOT: f32 = 1e-6;

/// `CCPlaceable::InMeleeReach` (slot 33, 0x0074D0A0): the walker's 3D distance to the placeable's centre (x, y and z of
/// +0x120) within 1.0 (0x0074D109), or the spot no nearer to the centre than the walker is (0x0074D163: d2 not below d1), or
/// the walker on the spot (`Vector4f::Distance` 0x004519D0 under 1e-6, 0x0074D183, tested at 0x0074D191). d1 and d2 are 3D
/// (the roots of x, y and z squared, 0x0074D0DC, the fourth lane not summed).
pub fn in_melee_reach(centre: Vec3, walker: Vec3, spot: Vec3) -> bool {
    let d1 = walker.distance(centre);
    let d2 = spot.distance(centre);
    d1 <= MELEE_REACH || d2 >= d1 || spot.distance(walker) < ON_SPOT
}

/// Slot 33's arrival of a use (0x0074D0A0, the later runs of ApproachMelee 0x007AA893): within 1.0 of the placeable's centre,
/// or no farther from it than the spot is, or on the spot ([`in_melee_reach`]). Only a placeable (the target's slot 0x24 not
/// null, 0x007AA89C) that is no door asks it on a later run (the object's byte
/// +0x638 is not 1); a door's walk, and one to an object that is no placeable, ends by the band alone. The door is the
/// object's `base_type` state, the byte +0x638 the
/// host sets at the placeable's template load (`GetPlaceableBaseType` 0x0065EFC0, `placeable_types.BaseType`).
pub fn use_arrived(world: &World, target: u32, here: Vec3, spot: Vec3) -> bool {
    let (Some(o), Some(place)) = (world.get(target), world.place(target)) else {
        return false;
    };
    if o.kind != ObjectType::Placeable || o.placeable.as_ref().and_then(|h| h.base_type) == Some(1) {
        return false;
    }
    in_melee_reach(place.position, here, spot)
}

/// Whether ApproachMelee asks slot 33 (InMeleeReach, 0x006A3D00) of the walker on this run (0x007AA200..0x007AA8A0): at the first
/// run for any target; on a later run only for a target that is no creature and whose +0x24 object's byte +0x638 is not 1
/// (the placeable that is no door, as [`in_melee_reach`]); a creature's later runs end by the band of its ring place alone.
pub fn reach_asked(world: &World, begun: bool, target: u32) -> bool {
    !begun
        || world.get(target).is_some_and(|o| {
            o.kind != ObjectType::Creature && o.placeable.as_ref().and_then(|h| h.base_type) != Some(1)
        })
}

/// The milliseconds between `ApproachMelee`'s re-asks of a use spot (its int 3, `PUSH 0x5dc` at 0x007AA71D, 0x007AA846,
/// 0x007AA8F6 and 0x007AA92D).
pub const USE_SPOT_RENEW_MS: i32 = 1500;

/// How far a use spot asked again must lie from the walk's (vector 1) to be its new goal, squared and flat: the float 0.01 at
/// 0x00AF7498, compared at 0x007AA994.
const USE_SPOT_MOVED_SQUARED: f32 = 0.01;

/// `ApproachMelee` (0x007AA560)'s later run toward an object that is no creature, whether the use spot is asked again
/// (0x007AA8DD..0x007AA92D): its int 3 (`renew_ms`) less the creature's update's milliseconds (`ObjectTimer` +8, read at
/// 0x007AA8EC) below 0 (`JNS` at 0x007AA8EF), or, else, the object moved from where the spot was last asked (`moved`:
/// [`goal_moved`] of vector 3 to vector 0, 0x007AA919). A re-ask sets int 3 back to 1500 (0x007AA92D); otherwise it keeps
/// what is left.
pub fn use_spot_due(renew_ms: &mut i32, ms: i32, moved: impl FnOnce() -> bool) -> bool {
    let left = renew_ms.wrapping_sub(ms);
    let due = left < 0 || moved();
    *renew_ms = if due { USE_SPOT_RENEW_MS } else { left };
    due
}

/// Whether a use spot asked again (`asked`) is the walk's new goal (0x007AA976..0x007AA9A2): the flat squared distance from
/// the walk's own (vector 1, `spot`; the differences floats, `SUBPS` at 0x007AA986) above 0.01 (`Vector3::LengthSquared2D`
/// 0x004EADB0; a NaN is no move, `TEST AH, 0x41`).
pub fn use_spot_moved(spot: Vec2, asked: Vec2) -> bool {
    (spot - asked).length_squared() > USE_SPOT_MOVED_SQUARED
}

/// A ranged approach's run: where the walker and the target stand, the sub-action's floats 0 and 1, whether the target is
/// seen (true where no sight is needed) and both personal spaces.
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

/// The milliseconds in a second of the approach countdown's arm: the double at 0x00AEBC00 (1000.0), the `FMUL` at 0x007AA312
/// (`ApproachRanged`) and 0x007AA6A8 (`ApproachMelee`).
const COUNTDOWN_MS_PER_SECOND: f64 = 1000.0;

/// An approach under way.
#[derive(Clone, Copy, Default)]
pub struct Approach {
    /// When it began (the creature's clock), for the timeout.
    pub started: f32,
    /// The command's float 5 ([`approach_timeout`]).
    pub timeout: Option<f32>,
    /// The creature's approach countdown in whole milliseconds (+0xCEC) and whether it runs (+0xCF0): armed by `ApproachMelee`
    /// (0x007AA6B8) and `ApproachRanged` (0x007AA322) as `ftol(float 5 x 1000)` with the flag its being above 0, counted down by
    /// `TickApproachTimer` (0x006A2D10) in the statue block of the creature's own update by its `ObjectTimer` milliseconds,
    /// and read by `ApproachTimedOut` (0x007A2210).
    pub countdown_ms: i32,
    pub ticking: bool,
    /// Where the approach is walking to (its place on the target's melee ring when the path was found).
    pub goal: Option<Vec2>,
    /// A ranged approach's band (sub-action 15, 0x007AA200): vector 1, the goal SetApproachGoal 0x007A6CA0 chose (the target's
    /// place with the least distance toward the walker, made safe: `move_update::plain_goal`), and float 2, written at the first
    /// run as the most less the least distance and after that only by the sight's cut, never by a re-goal.
    pub band: Option<Band>,
    /// The target's place when the goal was last chosen (vector 3, 0x007AA2C4 and 0x007AA3F5): the re-goal test
    /// (ApproachGoalMoved 0x007A50F0) measures the target against it, not the goal.
    pub seen: Vec2,
    /// A melee or ranged approach's first run is over (the sub-action's flag 0): ApproachMelee's slot 33 test is asked at the
    /// first run only, for a creature (0x007AA893).
    pub begun: bool,
    /// The goal was chosen again this update (SetApproachGoal sets flag 3 0x007A6D82): the path is searched again.
    pub regoaled: bool,
    /// A path search under way, answering 4 or a path not yet done (RequestPath 0x0073EA80 called once an update by the move
    /// update while flag 4 is set): the goal it keeps (new ends only when the walker is idle) and the calls it has had.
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
        // The arm: `ApproachMelee` 0x007AA560 at 0x007AA6A8 (`ApproachRanged` 0x007AA200 at 0x007AA312) multiplies float 5 by the
        // double [0x00AEBC00] (1000.0), `ftol`s it into +0xCEC and sets +0xCF0 to its being above 0, only where float 5 is above 0.
        // The product is the x87's of the float and the double, exact in an `f64` (a float's 24 bits times 1000's 10), and
        // truncated: a float 5 of 0.7 (0.69999999) is 699 ms, where the float's own product would round up to 700.
        let countdown_ms = timeout.map_or(0, |t| (f64::from(t) * COUNTDOWN_MS_PER_SECOND) as i32);
        Self {
            started: now,
            timeout,
            countdown_ms,
            ticking: countdown_ms > 0,
            ..Self::default()
        }
    }

    /// `TickApproachTimer` (0x006A2D10), `ms` the creature's update's milliseconds: the countdown runs while its flag is set,
    /// a plain 32-bit `SUB` (0x006A2D22) that wraps rather than stops.
    pub fn tick_approach_timer(&mut self, ms: i32) {
        if self.ticking {
            self.countdown_ms = self.countdown_ms.wrapping_sub(ms);
        }
    }

    /// The tick where the exe makes it: in the statue block of the creature's own update (`CCCreature::Update` 0x006BE4B0, the
    /// call after `UpdateThreatTable`), called where the creature's turn runs that block (`Turn::statue_block`), by the
    /// milliseconds its update is given (`ObjectTimer` +8, [`World::update_ms`], truncated to the integer the timer holds):
    /// `update_ms` is that.
    pub fn tick_in_update(&mut self, update_ms: f32) {
        self.tick_approach_timer(update_ms as i32);
    }

    /// `ApproachTimedOut` (0x007A2210; -10, [`TIMEOUT`]): for a command with a timeout (float 5 above 0) the countdown has run
    /// out, under 1 ms, which also sets the flag to whether it is still above 0 (`UpdateApproachTimeout` 0x0069F150).
    pub fn timed_out(&mut self) -> bool {
        if self.timeout.is_none() {
            return false;
        }
        self.ticking = self.countdown_ms > 0;
        self.countdown_ms < 1
    }

    /// Flag 3 of the update: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's
    /// and a moved target's), taken (cleared) as the update's search block takes it; else whether the goal has moved
    /// ([`goal_moved`]) from where the walk was last sent (vector 3: the goal of a search under way, else of the path walked;
    /// none yet on the first run). `stop_left` is [`goal_moved`]'s.
    pub fn goal_chosen(&mut self, here: Vec2, goal: Vec2, stop_left: f32) -> bool {
        let sent = self.search.map(|(g, _)| g).or(self.goal);
        std::mem::take(&mut self.regoaled) || goal_moved(sent, here, goal, stop_left)
    }

    /// A ranged approach's run before its walk (sub-action 15, 0x007AA200, then the band of the move update 0x007A9130): says
    /// whether it is over, arrived or given up for want of a sight (the flags' bit 4 turns the -6 into 1, 0x007A973E..0x007A976E;
    /// DAOLib dev/ABILITIES.md). `most` and `least` are floats 0 and 1, `spaces` both personal spaces (the cut's floor).
    /// The first run tests the target's own band, distance `least` to `most` with a sight, and answers 1 at once (0x007AA47B);
    /// else it chooses the goal (`regoal`, once) and float 2 = most - least. A later run chooses the goal again where the
    /// target has moved from where it was chosen (ApproachGoalMoved 0x007A50F0), keeping float 2. The band test is about the
    /// goal, not the target.
    pub fn ranged_over(&mut self, run: Ranged, regoal: impl FnOnce() -> Vec2) -> bool {
        let Ranged {
            here,
            target,
            most,
            least,
            sight,
            spaces,
            stop_left,
        } = run;
        let mut band = match self.band {
            Some(mut band) => {
                if goal_moved(Some(self.seen), here, target, stop_left) {
                    band.goal = regoal();
                    self.seen = target;
                    self.regoaled = true;
                }
                band
            }
            None => {
                let (most, least) = clamp_range(most, least);
                if sight && crate::game::combat::melee_ring::within_band(here, target, most, least) {
                    return true;
                }
                self.seen = target;
                self.regoaled = true;
                Band::ranged(regoal(), most, least)
            }
        };
        let (arrived, float2, gave_up) =
            crate::game::combat::attack::reach::ranged_run(band.holds(here), sight, band.float2, spaces);
        band.float2 = float2;
        self.band = Some(band);
        arrived || gave_up
    }

    /// Where the walk goes: vector 1, once [`Approach::ranged_over`] has chosen it.
    pub fn band_goal(&self) -> Option<Vec2> {
        self.band.map(|b| b.goal)
    }
}

/// The time a melee approach's look-ahead may spend: 0.003 s (the float at 0x00B211B0, `LookAheadApproach`'s fourth argument, the
/// same budget a path search has).
pub const LOOK_AHEAD_BUDGET: f32 = 0.003;

/// `MovementPath::LookAheadApproach` (0x00A62C90, called only by `ApproachMelee` 0x007AA560 at 0x007AA9FB): a melee approach's path
/// cut short once a waypoint has a clear line to the target. From the last waypoint down to the next one to walk to (`next`), each
/// waypoint is tried by `can_walk(waypoint, target)` (`Pathfinding::World::CanWalkStraightInArea` with flags 1, 1: stamps ignored)
/// until one is blocked or `elapsed()` has reached `budget` (the timer is started at the call: the caller's, since the exe's is the
/// pathfinding world's); the earliest of the unbroken run from the end is the one the path joins the target from. When that is the
/// next waypoint itself and the creature's own place `start` also has a clear line to the target, the waypoint becomes the target
/// and what follows is dropped (the creature walks straight); otherwise the target takes the place after the run's earliest
/// waypoint (`Path::SetWaypointAndTruncate` 0x00A483A0: set it, or add it past the end, and drop the rest). Answers whether the
/// path was rewritten. A path whose last waypoint is blocked, or with none left to walk to, is left as it is. The exe also leaves a
/// path whose search is under way (B+0x18 = 2) alone; nothing sets that state in the exe's movement code (see
/// [`crate::ai::multi_move`]), so it is not asked here.
pub fn look_ahead_approach(
    path: &mut Vec<Vec3>,
    next: usize,
    start: Vec3,
    target: Vec3,
    budget: f32,
    mut can_walk: impl FnMut(Vec3, Vec3) -> bool,
    mut elapsed: impl FnMut() -> f32,
) -> bool {
    let Some(last) = path.len().checked_sub(1).filter(|last| next <= *last) else {
        return false;
    };
    let mut best = None;
    for i in (next..=last).rev() {
        if !can_walk(path[i], target) {
            break;
        }
        best = Some(i);
        if elapsed() >= budget {
            break;
        }
    }
    let Some(best) = best else {
        return false;
    };
    let at = if best == next && can_walk(start, target) {
        next
    } else {
        best + 1
    };
    if at < path.len() {
        path[at] = target;
        path.truncate(at + 1);
    } else {
        path.push(target);
    }
    true
}

/// `MovementPath::IsGoalFarFromCameraFocus` (0x007C4B80, called by `MovementPath::Step` 0x00A62640 each time the search steps, which
/// stores it in the path's byte +0x8C): the walk's goal is farther in the plane than `FAR_FROM_FOCUS` from the camera rig's focus
/// ([`crate::interface::mode_effects::distance_to_focus_2d`](crate::gui::mode_effects::distance_to_focus_2d), `GameModes::DistanceToFocus2D` 0x007C4A10) while the mover's
/// parameter word +0xC (`MovementController` +0x2C, -1 from `MovementParameters`' constructor 0x00A62845) is above 2
/// (0x007C4B8F). Its readers: the leg's corner commit (0x00A4D4A5: a leg commits part of its path only where the byte is clear),
/// the driver's choice of the window and corner passes, and `IsSmoothingDone` (0x00A4C4A0: a done path with the byte set is
/// settled). The word is the creature's model level of detail when its model was built or it was placed
/// (`CCCreature::SetupMovementPath` 0x006A2A40 writes the model holder's slot 0x64 there at 0x006A2AB5, called from
/// `CCCreature::BuildModel` 0x006BDC70 and `CCCreature::SetLocation` 0x006B6BC0), so `level` is that level, 3 the farthest.
pub fn goal_far_from_camera_focus(level: i32, goal: Vec3, focus: Option<Vec3>) -> bool {
    level > 2 && crate::gui::mode_effects::distance_to_focus_2d(goal, focus) > FAR_FROM_FOCUS
}

/// The distance a goal must be past from the camera's focus, in metres (the double at 0x00B22B10, 29.0, compared at 0x007C4BB2).
pub const FAR_FROM_FOCUS: f32 = 29.0;

/// Whether the move update decides run or walk again (`SetMoving`, 0x007A935F): where the path's next waypoint index is 0, as on
/// a path given afresh (`fresh_path`), or the controller is not `moving` (`MovementController::IsMoving` 0x00A630E0,
/// [`crate::ai::movement::movement_controller::MovementController::is_moving`]).
pub fn decides_run_or_walk(fresh_path: bool, moving: bool) -> bool {
    fresh_path || !moving
}

/// RequestPath's time limit for each A* call of its slice, in seconds (0x0073EDEA-0x0073EE44): a factor of 1, or over AI
/// level 3 `level - 3 + 1.0` (the double at 0x00ADE218) at most 2.0 (the double at 0x00AE7108), times the scale at
/// 0x00C0C6A0 (1.0; RequestPath alone reads it) and 0.003 (the double at 0x00B1B7E0).
pub fn search_limit(level: i32) -> f32 {
    const SCALE: f32 = 1.0;
    // The double at 0x00B1B7E0.
    const SLICE_S: f32 = 0.003;
    // `CMP EAX, 0x3` in RequestPath (0x0073EA80, at 0x0073EDF2).
    let factor = if level > 3 {
        // `ADD EAX, -0x3` in RequestPath 0x0073EA80 (at 0x0073EDFB), the cap the double at 0x00AE7108.
        ((level - 3) as f32 + 1.0).min(2.0)
    } else {
        1.0
    };
    SCALE * factor * SLICE_S
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::movement::Motion;

    /// `SetMoving` is asked again (0x007A935F) for a path given afresh whatever the controller does, and for a path that
    /// grows only when the controller is not moving: its state is 0 (Idle), not walking, running, stopping or turning.
    #[test]
    fn a_fresh_path_decides_run_or_walk_and_a_grown_one_only_when_idle() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert!(
                decides_run_or_walk(true, motion != Motion::Idle),
                "a fresh path, {motion:?}"
            );
        }
        assert!(decides_run_or_walk(false, false));
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert!(
                !decides_run_or_walk(false, motion != Motion::Idle),
                "a grown path, {motion:?}"
            );
        }
    }

    /// 0x007A935F asks `IsMoving` (0x00A630E0), not the state: a drawn creature just gone idle, its anim controller not yet
    /// faded (+0x70 set by `SetState` 0x00A69C90), is moving, so a growing path keeps its run or walk; not drawn, it decides.
    #[test]
    fn a_grown_path_keeps_run_or_walk_while_the_anim_controller_has_not_faded() {
        let mut walker = crate::ai::movement::movement_controller::MovementController::<()>::default();
        walker.set_state(Motion::Moving);
        walker.set_state(Motion::Idle);
        assert!(!decides_run_or_walk(false, walker.is_moving(true, true)));
        assert!(decides_run_or_walk(false, walker.is_moving(true, false)));
        // A controller that is off (+0x75 clear, a bound creature's) is not moving: it decides again.
        assert!(decides_run_or_walk(false, walker.is_moving(false, true)));
        assert!(decides_run_or_walk(true, walker.is_moving(true, true)));
    }

    /// The approach's timeout is a countdown in whole milliseconds, ticked by the creature's update (0x006A2D10), out at 1 ms
    /// or less (0x0069F150); a command with no float 5 never times out, and a creature not ticked does not either.
    #[test]
    fn the_approach_times_out_on_a_millisecond_countdown() {
        let mut a = Approach::new(0.0, Some(1.0));
        assert_eq!((a.countdown_ms, a.ticking), (1000, true));
        assert!(!a.timed_out());
        for _ in 0..62 {
            a.tick_approach_timer(16);
        }
        // 1000 - 62 x 16 = 8: not yet.
        assert!(!a.timed_out());
        a.tick_approach_timer(8);
        assert_eq!(a.countdown_ms, 0);
        assert!(a.timed_out(), "0 is under 1");
        assert!(!a.ticking, "and the flag drops with it");
        a.tick_approach_timer(16);
        assert_eq!(a.countdown_ms, 0, "a countdown that is out stops counting");
        let mut none = Approach::new(0.0, None);
        none.tick_approach_timer(5000);
        assert!(!none.timed_out());
        let mut idle = Approach::new(0.0, Some(0.5));
        assert!(!idle.timed_out());
        assert_eq!(idle.countdown_ms, 500);
    }

    /// `UpdateApproachTimeout` (0x0069F150): the flag (+0xCF0) becomes the countdown's (+0xCEC) being above 0, whatever it was.
    #[test]
    fn update_approach_timeout_sets_the_flag_to_the_countdown_above_zero() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = 1;
        a.ticking = false;
        a.timed_out();
        assert!(a.ticking, "1 is above 0: the flag is set again");
        a.countdown_ms = 0;
        a.timed_out();
        assert!(!a.ticking, "0 is not above 0");
    }

    /// `UpdateApproachTimeout` (0x0069F150): the answer is the countdown's being under 1, the flag's opposite.
    #[test]
    fn update_approach_timeout_answers_the_countdown_under_one() {
        let mut a = Approach::new(0.0, Some(1.0));
        for (ms, out) in [(2, false), (1, false), (0, true), (-1, true)] {
            a.countdown_ms = ms;
            assert_eq!(a.timed_out(), out, "{ms} ms");
            assert_eq!(a.ticking, !out, "{ms} ms: the flag is the answer's opposite");
        }
    }

    /// `UpdateApproachTimeout` (0x0069F150, SETG): the test is signed; a countdown run past 0 is out, not a large count.
    #[test]
    fn update_approach_timeout_reads_a_negative_countdown_as_out() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = i32::MIN;
        assert!(a.timed_out());
        assert!(!a.ticking);
        let mut b = Approach::new(0.0, Some(0.5));
        b.tick_approach_timer(506);
        assert_eq!(b.countdown_ms, -6);
        assert!(b.timed_out(), "a tick past 0 times out");
    }

    /// `UpdateApproachTimeout` (0x0069F150) only reads the countdown: asking again gives the same answer and flag.
    #[test]
    fn update_approach_timeout_leaves_the_countdown_alone() {
        for ms in [7, 0, -3] {
            let mut a = Approach::new(0.0, Some(1.0));
            a.countdown_ms = ms;
            let first = (a.timed_out(), a.ticking);
            assert_eq!(a.countdown_ms, ms);
            assert_eq!((a.timed_out(), a.ticking), first);
            assert_eq!(a.countdown_ms, ms);
        }
    }

    /// The caller `ApproachTimedOut` (0x007A2210) asks `UpdateApproachTimeout` only for a command with a timeout: with none the
    /// flag is not touched and it never times out, even on a countdown of 0.
    #[test]
    fn approach_timed_out_without_a_timeout_does_not_update_the_flag() {
        let mut a = Approach::new(0.0, None);
        assert_eq!(a.countdown_ms, 0);
        a.ticking = true;
        assert!(!a.timed_out());
        assert!(a.ticking, "the flag is left as it was");
    }

    fn command_with_float5(f5: f32) -> CommandData {
        CommandData {
            floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, f5],
            ..CommandData::default()
        }
    }

    /// `ApproachTimedOut` (0x007A2210, FCOMP at 0x007A221B, JNZ at 0x007A2226): a float 5 of 0 or below is no timeout; the
    /// answer is false and the flag is left alone, even on a countdown run out.
    #[test]
    fn approach_timed_out_with_float5_not_above_zero_is_false_and_leaves_the_flag() {
        for f5 in [0.0, -0.0, -1.0, -1000.0] {
            let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(f5)));
            a.countdown_ms = -5;
            a.ticking = true;
            assert!(!a.timed_out(), "float 5 of {f5}");
            assert!(a.ticking, "float 5 of {f5}: the flag is left as it was");
            assert_eq!(a.countdown_ms, -5);
        }
    }

    /// `ApproachTimedOut` (0x007A2210): a NaN float 5 compares unordered (C0 and C3 set), so the JNZ at 0x007A2226 is taken:
    /// no timeout.
    #[test]
    fn approach_timed_out_with_a_nan_float5_is_no_timeout() {
        let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(f32::NAN)));
        a.countdown_ms = 0;
        a.ticking = true;
        assert!(!a.timed_out());
        assert!(a.ticking);
    }

    /// `ApproachTimedOut` (0x007A2210): with float 5 above 0 the answer is `UpdateApproachTimeout`'s (0x0069F150), the
    /// countdown under 1, signed.
    #[test]
    fn approach_timed_out_with_a_timeout_answers_the_countdown_under_one() {
        let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(0.25)));
        assert_eq!(a.countdown_ms, 250);
        for (ms, out) in [(250, false), (1, false), (0, true), (-1, true), (i32::MIN, true)] {
            a.countdown_ms = ms;
            assert_eq!(a.timed_out(), out, "{ms} ms");
        }
    }

    /// `ApproachTimedOut` (0x007A2210) through `UpdateApproachTimeout` (0x0069F150 at 0x0069F15A): with float 5 above 0 the
    /// flag becomes the countdown above 0, whatever it was, set again as well as dropped.
    #[test]
    fn approach_timed_out_with_a_timeout_sets_the_flag_to_the_countdown_above_zero() {
        let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(1.0)));
        a.countdown_ms = 3;
        a.ticking = false;
        assert!(!a.timed_out());
        assert!(a.ticking, "set again");
        a.countdown_ms = 0;
        assert!(a.timed_out());
        assert!(!a.ticking, "dropped");
    }

    /// `ApproachTimedOut` (0x007A2210) only reads the countdown: asked twice it answers the same and the count is unchanged.
    #[test]
    fn approach_timed_out_leaves_the_countdown_alone() {
        for ms in [9, 0, -4] {
            let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(1.0)));
            a.countdown_ms = ms;
            let first = (a.timed_out(), a.ticking);
            assert_eq!((a.timed_out(), a.ticking), first);
            assert_eq!(a.countdown_ms, ms);
        }
    }

    /// `TickApproachTimer` (0x006A2D10, SUB at 0x006A2D22): with the flag set the countdown loses the update's milliseconds.
    #[test]
    fn tick_approach_timer_takes_the_milliseconds_off_while_ticking() {
        let mut a = Approach::new(0.0, Some(1.0));
        assert!(a.ticking);
        a.tick_approach_timer(16);
        assert_eq!(a.countdown_ms, 984);
        a.tick_approach_timer(100);
        assert_eq!(a.countdown_ms, 884);
    }

    /// `TickApproachTimer` (0x006A2D10, JZ 0x006A2D28): with the flag clear nothing changes.
    #[test]
    fn tick_approach_timer_does_nothing_with_the_flag_clear() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.ticking = false;
        a.tick_approach_timer(16);
        a.tick_approach_timer(5000);
        assert_eq!(a.countdown_ms, 1000);
        assert!(!a.ticking);
    }

    /// `TickApproachTimer` (0x006A2D10): no clamp at 0, a tick larger than what is left takes the countdown below it.
    #[test]
    fn tick_approach_timer_runs_below_zero() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = 5;
        a.tick_approach_timer(16);
        assert_eq!(a.countdown_ms, -11);
    }

    /// `TickApproachTimer` (0x006A2D10) never stores the flag: it keeps counting past 0 until `UpdateApproachTimeout`
    /// (0x0069F150) drops it, which then stops the count.
    #[test]
    fn tick_approach_timer_leaves_the_flag_to_update_approach_timeout() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = 10;
        a.tick_approach_timer(10);
        assert!(a.ticking, "0 left, but the tick does not drop the flag");
        a.tick_approach_timer(10);
        assert_eq!(a.countdown_ms, -10, "still counting");
        assert!(a.ticking);
        assert!(a.timed_out());
        assert!(!a.ticking);
        a.tick_approach_timer(10);
        assert_eq!(a.countdown_ms, -10, "the flag dropped, the count stops");
    }

    /// `TickApproachTimer` (0x006A2D10, SUB dword at 0x006A2D22): 32-bit two's complement, wrapping past the least int.
    #[test]
    fn tick_approach_timer_wraps_as_a_32_bit_sub() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = i32::MIN;
        a.tick_approach_timer(1);
        assert_eq!(a.countdown_ms, i32::MAX);
    }

    /// The tick's milliseconds are the `ObjectTimer`'s int (+8): the update's milliseconds truncated, not rounded.
    #[test]
    fn tick_in_update_ticks_by_the_truncated_milliseconds() {
        let mut a = Approach::new(0.0, Some(1.0));
        a.tick_in_update(16.9);
        assert_eq!(a.countdown_ms, 984);
    }

    /// `ClampRangeFloats` (0x007A2290..0x007A22AE): a negative float 0 becomes 0, one not negative is kept.
    #[test]
    fn clamp_range_floors_a_negative_most_at_zero() {
        assert_eq!(clamp_range(-1.0, 0.0), (0.0, 0.0));
        assert_eq!(clamp_range(2.0, 0.0), (2.0, 0.0));
    }

    /// 0x007A22B0..0x007A22D0: a negative float 1 becomes 0, one not negative is kept.
    #[test]
    fn clamp_range_floors_a_negative_least_at_zero() {
        assert_eq!(clamp_range(2.0, -1.0), (2.0, 0.0));
        assert_eq!(clamp_range(-1.0, -2.0), (0.0, 0.0));
        assert_eq!(clamp_range(2.0, 1.0), (2.0, 1.0));
    }

    /// 0x007A22D8..0x007A22ED: after both clamps float 0 is raised to float 1 when below it; float 1 is never lowered.
    #[test]
    fn clamp_range_raises_most_to_least() {
        assert_eq!(clamp_range(1.0, 3.0), (3.0, 3.0));
        assert_eq!(clamp_range(-5.0, 1.5), (1.5, 1.5));
        assert_eq!(clamp_range(4.0, 3.0), (4.0, 3.0));
    }

    /// While an approach has no away distance, its target shall be refused where it stands in another area than the
    /// walker or is the walker itself, and taken where it is another object of the walker's area; a target that is not
    /// there is the life test's to refuse. [ApproachTargetValid 0x007A59C0: 0x007A59F2 and the ids' compare]
    #[test]
    fn a_target_elsewhere_or_the_walker_itself_is_refused() {
        let (mut w, area) = crate::test_support::world();
        let walker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let near = crate::test_support::creature(&mut w, area, 0, Vec3::X);
        let far = crate::test_support::creature(&mut w, area, 0, Vec3::X);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.place_mut(far).unwrap().area = elsewhere;
        assert!(!elsewhere_or_itself(&w, walker, near));
        assert!(elsewhere_or_itself(&w, walker, far));
        assert!(elsewhere_or_itself(&w, walker, walker));
        assert!(!elsewhere_or_itself(
            &w,
            walker,
            crate::scripting::value::OBJECT_INVALID
        ));
    }

    /// Unordered compares (TEST AH,0x41 at 0x007A2298, JP at 0x007A22BB and 0x007A22E3): a NaN is not clamped and skips
    /// the raise.
    #[test]
    fn clamp_range_leaves_a_nan_and_skips_the_raise() {
        let (most, least) = clamp_range(f32::NAN, 2.0);
        assert!(most.is_nan());
        assert_eq!(least, 2.0);
        let (most, least) = clamp_range(1.0, f32::NAN);
        assert_eq!(most, 1.0);
        assert!(least.is_nan());
        let (most, least) = clamp_range(-1.0, f32::NAN);
        assert_eq!(most, 0.0);
        assert!(least.is_nan());
    }

    /// A float equal to 0 is not clamped (C3 skips at 0x007A229B), so -0.0 keeps its sign; equal floats are kept.
    #[test]
    fn clamp_range_keeps_negative_zero_and_equal_floats() {
        let (most, least) = clamp_range(-0.0, -0.0);
        assert!(most == 0.0 && most.is_sign_negative());
        assert!(least == 0.0 && least.is_sign_negative());
        assert_eq!(clamp_range(2.5, 2.5), (2.5, 2.5));
    }

    #[test]
    fn an_approach_target_is_valid_unless_dead_or_oneself() {
        assert!(target_gone(true, false, false, false, 0.0));
        assert!(!target_gone(true, true, false, false, 0.0));
        assert!(target_gone(false, false, false, true, 0.0));
        assert!(!target_gone(false, false, false, true, 1.0));
        assert!(target_gone(false, false, true, false, 1.0));
    }

    #[test]
    fn the_band_is_float_two_and_five_centimetres_about_the_goal() {
        let band = Band::ranged(Vec2::new(10.0, 0.0), 0.1, 0.0);
        assert!((band.float2 - 0.1).abs() < 1e-6);
        assert!(band.holds(Vec2::new(10.14, 0.0)));
        assert!(!band.holds(Vec2::new(10.16, 0.0)));
        // Float 2 is the difference of the floats, and 0 where float 1 is the greater (raised, so 0).
        assert!((Band::ranged(Vec2::ZERO, 5.0, 2.0).float2 - 3.0).abs() < 1e-6);
        assert_eq!(Band::ranged(Vec2::ZERO, 1.0, 3.0).float2, 0.0);
        // A band of most 0 holds within the double slack (0x00AF70B0); 0.05 as a float is a hair above it, so out
        // (WithinBand 0x007A3090, [`crate::game::combat::melee_ring::within_band`]).
        assert!(Band::ranged(Vec2::ZERO, 0.0, 0.0).holds(Vec2::new(0.04, 0.0)));
        assert!(!Band::ranged(Vec2::ZERO, 0.0, 0.0).holds(Vec2::new(0.05, 0.0)));
    }

    fn run(here: f32, target: f32, sight: bool) -> Ranged {
        Ranged {
            here: Vec2::new(here, 0.0),
            target: Vec2::new(target, 0.0),
            most: 10.0,
            least: 1.0,
            sight,
            spaces: 1.0,
            stop_left: 0.0,
        }
    }

    const ORIGIN: Option<Vec2> = Some(Vec2::new(0.0, 0.0));

    /// `ApproachGoalMoved` 0x007A50F0: the distance is flat, x and y both counting (creature +0x120 and +0x124): a walker 5 m
    /// off along y alone is far, so a 1 m move is not one.
    #[test]
    fn goal_moved_measures_the_flat_distance_over_x_and_y() {
        assert!(!goal_moved(ORIGIN, Vec2::new(0.0, 5.0), Vec2::new(1.0, 0.0), 0.0));
        assert!(goal_moved(ORIGIN, Vec2::new(0.0, 3.0), Vec2::new(1.0, 0.0), 0.0));
        // 3-4-5 over both axes: 5 m, far.
        assert!(!goal_moved(ORIGIN, Vec2::new(3.0, 4.0), Vec2::new(1.0, 0.0), 0.0));
    }

    /// The distance is the walker's to vector 3 (where the walk was sent), not to vector 0 (the goal now).
    #[test]
    fn goal_moved_measures_the_walker_against_where_it_was_sent_not_the_goal_now() {
        // 3.5 m from where it was sent (near), 4.5 m from the goal now: near, so a 1 m move is one.
        assert!(goal_moved(ORIGIN, Vec2::new(3.5, 0.0), Vec2::new(-1.0, 0.0), 0.0));
        // 5 m from where it was sent (far), 4 m from the goal now: far, so a 1 m move is not one.
        assert!(!goal_moved(ORIGIN, Vec2::new(5.0, 0.0), Vec2::new(1.0, 0.0), 0.0));
    }

    /// The stop clip's travel still to come (`StopClipTravelLeft` 0x00A636B0) is taken off the distance first: 4.5 m with
    /// 0.6 m of stop to play is near; more stop than distance leaves nothing moved.
    #[test]
    fn goal_moved_takes_the_stop_clips_travel_off_the_distance() {
        assert!(goal_moved(ORIGIN, Vec2::new(4.5, 0.0), Vec2::new(0.5, 0.0), 0.6));
        assert!(!goal_moved(ORIGIN, Vec2::new(4.5, 0.0), Vec2::new(0.5, 0.0), 0.0));
        assert!(!goal_moved(ORIGIN, Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0), 2.5));
        assert!(!goal_moved(ORIGIN, Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0), 2.0));
    }

    /// A distance at most `REPATH_EPSILON` (0x00B21168), equal included, moves nothing, however far the goal went.
    #[test]
    fn goal_moved_answers_false_at_most_the_epsilon_from_where_it_was_sent() {
        let far = Vec2::new(3.0, 0.0);
        assert!(!goal_moved(ORIGIN, Vec2::new(0.0, 0.0), far, 0.0));
        assert!(!goal_moved(ORIGIN, Vec2::new(REPATH_EPSILON, 0.0), far, 0.0));
        assert!(goal_moved(ORIGIN, Vec2::new(REPATH_EPSILON * 2.0, 0.0), far, 0.0));
    }

    /// A NaN distance is unordered against the epsilon (`TEST AH, 0x41` at 0x007A5184): nothing has moved.
    #[test]
    fn goal_moved_answers_false_for_a_nan_distance() {
        let far = Vec2::new(3.0, 0.0);
        assert!(!goal_moved(ORIGIN, Vec2::new(f32::NAN, 0.0), far, 0.0));
        assert!(!goal_moved(ORIGIN, Vec2::new(2.0, 0.0), far, f32::NAN));
    }

    /// Up to `REPATH_NEAR` (4 included) the band's most is 0: a move past the band's 0.05 slack is one, within it none.
    #[test]
    fn goal_moved_near_follows_any_move_past_the_bands_slack() {
        assert!(goal_moved(ORIGIN, Vec2::new(3.0, 0.0), Vec2::new(0.1, 0.0), 0.0));
        assert!(!goal_moved(ORIGIN, Vec2::new(3.0, 0.0), Vec2::new(0.0, 0.04), 0.0));
        assert!(goal_moved(
            ORIGIN,
            Vec2::new(REPATH_NEAR, 0.0),
            Vec2::new(0.1, 0.0),
            0.0
        ));
        // 0.05 as a float is a hair above the double slack (WithinBand 0x007A3090): out of a band of most 0.
        assert!(goal_moved(ORIGIN, Vec2::new(3.0, 0.0), Vec2::new(0.05, 0.0), 0.0));
    }

    /// Beyond `REPATH_NEAR` the band's most is `REPATH_FAR_TOLERANCE`: a move past 1.55 is one, within it none.
    #[test]
    fn goal_moved_far_follows_only_a_move_past_the_far_tolerance() {
        assert!(!goal_moved(ORIGIN, Vec2::new(4.5, 0.0), Vec2::new(0.1, 0.0), 0.0));
        assert!(!goal_moved(ORIGIN, Vec2::new(10.0, 0.0), Vec2::new(1.54, 0.0), 0.0));
        assert!(goal_moved(ORIGIN, Vec2::new(10.0, 0.0), Vec2::new(1.56, 0.0), 0.0));
        assert!(!goal_moved(
            ORIGIN,
            Vec2::new(10.0, 0.0),
            Vec2::new(0.0, REPATH_FAR_TOLERANCE),
            0.0
        ));
    }

    /// The answer is `!WithinBand(vector 3, vector 0, tolerance, 0)`: least is 0, so a goal back on the spot is no move.
    #[test]
    fn goal_moved_is_the_negation_of_the_band_with_least_zero() {
        let sent = Vec2::new(2.0, -1.0);
        for (here, now) in [
            (Vec2::new(4.0, -1.0), Vec2::new(2.0, -1.0)),
            (Vec2::new(4.0, -1.0), Vec2::new(2.3, -1.0)),
            (Vec2::new(9.0, -1.0), Vec2::new(3.0, -1.0)),
            (Vec2::new(9.0, -1.0), Vec2::new(4.0, -1.0)),
        ] {
            let d = here.distance(sent);
            let most = if d > REPATH_NEAR { REPATH_FAR_TOLERANCE } else { 0.0 };
            assert_eq!(
                goal_moved(Some(sent), here, now, 0.0),
                !crate::game::combat::melee_ring::within_band(sent, now, most, 0.0)
            );
        }
    }

    /// Paragon's own first run: no goal sent yet, the first is chosen.
    #[test]
    fn goal_moved_with_no_goal_sent_yet_chooses_one() {
        assert!(goal_moved(None, Vec2::new(4.5, 0.0), Vec2::new(0.5, 0.0), 0.0));
    }

    #[test]
    fn a_ranged_approach_ends_in_the_band_about_its_goal_not_the_target() {
        let mut approach = Approach::default();
        // The goal is 1 m (the least) from the target toward the walker; float 2 is 9: it stops 10 m from the target.
        assert!(!approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0)));
        assert_eq!(approach.band_goal(), Some(Vec2::new(1.0, 0.0)));
        assert!(!approach.ranged_over(run(10.2, 0.0, true), || unreachable!()));
        assert!(approach.ranged_over(run(10.0, 0.0, true), || unreachable!()));
    }

    #[test]
    fn a_ranged_approach_in_range_with_a_sight_answers_at_its_first_run() {
        let mut approach = Approach::default();
        assert!(approach.ranged_over(run(6.0, 0.0, true), || unreachable!()));
        // Without a sight it walks to the goal instead.
        let mut approach = Approach::default();
        assert!(!approach.ranged_over(run(6.0, 0.0, false), || Vec2::new(1.0, 0.0)));
    }

    #[test]
    fn a_target_that_moved_gives_a_new_goal_and_keeps_float_two() {
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0));
        approach.ranged_over(run(30.0, 0.2, true), || unreachable!());
        approach.ranged_over(run(30.0, 5.0, true), || Vec2::new(6.0, 0.0));
        assert_eq!(approach.band_goal(), Some(Vec2::new(6.0, 0.0)));
        assert_eq!(approach.band.map(|b| b.float2), Some(9.0));
        assert!(approach.regoaled);
    }

    /// `ApproachMelee` (0x007AA560) at 0x007AA8DD..0x007AA905: int 3 less the update's ms, kept while not below 0 and the
    /// target unmoved; below 0 (`JNS` not taken) the spot is due and int 3 is 1500 again; exactly 0 left is not due.
    #[test]
    fn approach_melee_0x007aa560_asks_the_spot_again_when_int_3_runs_below_0() {
        let mut left = USE_SPOT_RENEW_MS;
        assert!(!use_spot_due(&mut left, 50, || false));
        assert_eq!(left, USE_SPOT_RENEW_MS - 50);
        let mut left = 50;
        assert!(!use_spot_due(&mut left, 50, || false), "0 left is not below 0");
        assert_eq!(left, 0);
        let mut left = 50;
        assert!(use_spot_due(&mut left, 51, || false));
        assert_eq!(left, USE_SPOT_RENEW_MS);
    }

    /// 0x007AA90C..0x007AA92D: with int 3 not run out, a target moved from vector 3 (ApproachGoalMoved) makes the spot due and
    /// sets int 3 back to 1500; run out, the move is not asked (0x007AA905 `JNZ 0x007aa92d`).
    #[test]
    fn approach_melee_0x007aa560_asks_the_spot_again_when_the_target_moved() {
        let mut left = 700;
        assert!(use_spot_due(&mut left, 50, || true));
        assert_eq!(left, USE_SPOT_RENEW_MS);
        let mut left = 10;
        assert!(use_spot_due(&mut left, 50, || panic!("not asked once int 3 is out")));
        // With the walker far from vector 3, a target moved 2 m from it is a move; one moved 1 m is not.
        let (sent, here) = (Vec2::new(10.0, 0.0), Vec2::ZERO);
        let mut left = 700;
        assert!(use_spot_due(&mut left, 50, || goal_moved(
            Some(sent),
            here,
            Vec2::new(10.0, 2.0),
            0.0
        )));
        let mut left = 700;
        assert!(!use_spot_due(&mut left, 50, || goal_moved(
            Some(sent),
            here,
            Vec2::new(10.0, 1.0),
            0.0
        )));
    }

    /// 0x007AA976..0x007AA9A2: the spot asked again is the new goal only where its flat squared distance from vector 1 is above
    /// 0.01 (0.1 m); z plays no part, and a NaN is no move.
    #[test]
    fn approach_melee_0x007aa560_a_new_spot_is_the_goal_only_past_a_tenth_of_a_metre() {
        let spot = Vec2::new(2.0, 0.0);
        assert!(!use_spot_moved(spot, spot));
        assert!(!use_spot_moved(spot, Vec2::new(2.05, 0.05)));
        assert!(!use_spot_moved(spot, Vec2::new(2.1, 0.0)), "exactly 0.1 m is not above");
        assert!(use_spot_moved(spot, Vec2::new(2.0, 0.11)));
        assert!(!use_spot_moved(spot, Vec2::new(f32::NAN, 0.0)));
    }

    /// A run of a ranged approach along x with the floats as given and no stop clip.
    fn ranged(here: f32, target: f32, most: f32, least: f32, sight: bool) -> Ranged {
        Ranged {
            here: Vec2::new(here, 0.0),
            target: Vec2::new(target, 0.0),
            most,
            least,
            sight,
            spaces: 1.0,
            stop_left: 0.0,
        }
    }

    /// `ApproachRanged` (0x007AA200) arms the countdown at its first run as `ftol(float 5 x 1000.0)`, the float times the double
    /// on the x87 (0x007AA312) and truncated, the flag its being above 0 (0x007AA31F): 0.7 (a float of 0.69999999) is 699.
    #[test]
    fn approach_ranged_arms_the_countdown_by_the_doubles_product_truncated() {
        for (seconds, ms) in [(1.0, 1000), (0.25, 250), (0.7, 699), (2.5, 2500)] {
            let a = Approach::new(0.0, approach_timeout(&command_with_float5(seconds)));
            assert_eq!((a.countdown_ms, a.ticking), (ms, true), "{seconds}");
        }
        // Above 0 but under a millisecond: armed at 0, the flag clear.
        let a = Approach::new(0.0, approach_timeout(&command_with_float5(0.0004)));
        assert_eq!((a.countdown_ms, a.ticking), (0, false));
    }

    /// A float 5 of 0 or less, or a NaN, arms nothing (0x007AA310): no countdown runs and the approach never times out.
    #[test]
    fn approach_ranged_arms_no_countdown_for_a_float_5_not_above_0() {
        for f5 in [0.0, -0.0, -2.0, f32::NAN] {
            let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(f5)));
            assert_eq!((a.countdown_ms, a.ticking), (0, false), "{f5}");
            a.tick_approach_timer(10_000);
            assert!(!a.timed_out(), "{f5}");
        }
    }

    /// The first run's float 2 is most - least after ClampRangeFloats (0x007A2270), 0 where that is below 0 (0x007AA3A7).
    #[test]
    fn approach_ranged_sets_float_2_to_the_clamped_most_less_least() {
        let far_goal = || Vec2::new(-100.0, 0.0);
        for ((most, least), float2) in [
            ((10.0, 1.0), 9.0),
            ((1.0, 3.0), 0.0),
            ((-1.0, -2.0), 0.0),
            ((4.0, -2.0), 4.0),
        ] {
            let mut a = Approach::default();
            a.ranged_over(ranged(50.0, 0.0, most, least, true), far_goal);
            assert_eq!(a.band.map(|b| b.float2), Some(float2), "{most} {least}");
        }
    }

    /// The first run answers 1 at once, with no goal chosen, for a walker within the clamped band [least, most] (and its
    /// 0.05 slack, WithinBand 0x007A3090) about the target, who sees it (0x007AA47B).
    #[test]
    fn approach_ranged_answers_at_once_in_the_targets_band_with_a_sight() {
        for here in [1.0, 6.0, 10.0, 10.04] {
            let mut a = Approach::default();
            assert!(
                a.ranged_over(ranged(here, 0.0, 10.0, 1.0, true), || unreachable!()),
                "{here}"
            );
            assert!(a.band.is_none() && !a.regoaled, "{here}");
        }
        // The band is the clamped one: a most below the least is raised to it.
        let mut a = Approach::default();
        assert!(a.ranged_over(ranged(3.0, 0.0, 1.0, 3.0, true), || unreachable!()));
    }

    /// Outside the band (nearer than the least, or farther than the most) or with no sight, the first run records the target's
    /// place (vector 3) and chooses the goal (SetApproachGoal 0x007A6CA0, flag 3).
    #[test]
    fn approach_ranged_chooses_the_goal_outside_the_band_or_without_a_sight() {
        for (here, sight) in [(0.5, true), (11.0, true), (6.0, false)] {
            let mut a = Approach::default();
            let target = 2.0;
            a.ranged_over(ranged(here + target, target, 10.0, 1.0, sight), || {
                Vec2::new(-100.0, 0.0)
            });
            assert_eq!(a.band_goal(), Some(Vec2::new(-100.0, 0.0)), "{here} {sight}");
            assert_eq!(a.seen, Vec2::new(target, 0.0), "{here} {sight}");
            assert!(a.regoaled, "{here} {sight}");
        }
    }

    /// A later run whose target moved from vector 3 (ApproachGoalMoved 0x007A50F0) records its new place and chooses the goal
    /// again; float 2 is not written again.
    #[test]
    fn approach_ranged_regoals_a_moved_target_and_keeps_float_2() {
        let mut a = Approach::default();
        a.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0));
        a.regoaled = false;
        a.ranged_over(ranged(30.0, 5.0, 4.0, 0.0, true), || Vec2::new(6.0, 0.0));
        assert_eq!(a.band_goal(), Some(Vec2::new(6.0, 0.0)));
        assert_eq!(a.seen, Vec2::new(5.0, 0.0));
        assert_eq!(a.band.map(|b| b.float2), Some(9.0));
        assert!(a.regoaled);
    }

    /// A later run whose target has not moved (far off, within the 1.55 m tolerance) keeps its goal and chooses none.
    #[test]
    fn approach_ranged_keeps_the_goal_of_a_target_that_has_not_moved() {
        let mut a = Approach::default();
        a.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0));
        a.regoaled = false;
        a.ranged_over(ranged(30.0, 0.2, 10.0, 1.0, true), || unreachable!());
        assert_eq!(a.band_goal(), Some(Vec2::new(1.0, 0.0)));
        assert_eq!(a.seen, Vec2::ZERO);
        assert!(!a.regoaled);
    }

    /// A later run answers -10 (0x007AA528) once the armed countdown is under 1 ms (`ApproachTimedOut` 0x007A2210).
    #[test]
    fn approach_ranged_times_out_once_the_countdown_runs_out() {
        let mut a = Approach::new(0.0, approach_timeout(&command_with_float5(0.05)));
        a.tick_approach_timer(49);
        assert!(!a.timed_out());
        a.tick_approach_timer(1);
        assert!(a.timed_out());
        assert_eq!(TIMEOUT, -10);
    }

    /// `SetApproachGoal` 0x007A6CA0: any float 4 but 0, negative too, asks `ChooseAwayGoal` (0x007A5450); 0 (either sign)
    /// asks `PlainApproachGoal` (0x007A31C0).
    #[test]
    fn set_approach_goal_asks_the_away_goal_for_any_float_4_but_0() {
        assert!(!asks_away_goal(0.0));
        assert!(!asks_away_goal(-0.0));
        assert!(asks_away_goal(5.0));
        assert!(asks_away_goal(-1.0));
        assert!(asks_away_goal(f32::MIN_POSITIVE));
    }

    /// A NaN float 4 is unordered against 0 (`TEST AH, 0x44; JP` taken at 0x007A6D12): the away goal is asked.
    #[test]
    fn set_approach_goal_asks_the_away_goal_for_a_nan_float_4() {
        assert!(asks_away_goal(f32::NAN));
    }

    /// An away goal not found (`ChooseAwayGoal` answering 0) gives no goal: nothing is written to vector 1 and flag 3 is not
    /// set (0x007A6D6C). With no point free, the chooser finds none.
    #[test]
    fn set_approach_goal_writes_nothing_when_no_away_goal_is_found() {
        assert!(asks_away_goal(3.0));
        let goal = crate::game::approach::away_goal::flee_goal(
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
            3.0,
            0.5,
            &mut |_| 0,
            &|_, _| false,
            &|_| true,
        );
        assert_eq!(goal, None);
        // The approach's own state is untouched by a goal not chosen: no flag 3.
        let approach = Approach::default();
        assert!(approach.band_goal().is_none());
        assert!(!approach.regoaled);
    }

    /// A goal found replaces vector 1, the place it was chosen about (SetVector(1) at 0x007A6D77): the band is about the
    /// goal, and a re-goal moves it.
    #[test]
    fn set_approach_goal_writes_the_goal_found_to_vector_1() {
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0));
        assert_eq!(approach.band_goal(), Some(Vec2::new(1.0, 0.0)));
        approach.ranged_over(run(30.0, 5.0, true), || Vec2::new(6.0, 0.0));
        assert_eq!(approach.band_goal(), Some(Vec2::new(6.0, 0.0)));
    }

    /// A goal found sets flag 3 (SetFlag(3, 1) at 0x007A6D82): the move update's search block takes it once, searching again,
    /// and clears it.
    #[test]
    fn set_approach_goal_sets_flag_3_which_the_update_takes_once() {
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0));
        assert!(approach.regoaled);
        let (here, goal) = (Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0));
        approach.goal = Some(goal);
        // On the goal it was sent to, nothing has moved: only the flag says search.
        assert!(approach.goal_chosen(here, goal, 0.0));
        assert!(!approach.regoaled);
        assert!(!approach.goal_chosen(here, goal, 0.0));
    }

    /// The plain branch always answers 1 (MOV BL, 1 at 0x007A6CF7): float 4 of 0 never fails for want of a goal; the plain
    /// goal is taken whatever it is.
    #[test]
    fn set_approach_goal_plain_always_takes_its_goal() {
        assert!(!asks_away_goal(0.0));
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(0.0, 0.0));
        assert_eq!(approach.band_goal(), Some(Vec2::new(0.0, 0.0)));
        assert!(approach.regoaled);
    }

    /// A wall at x = 3 below y = 2: a line that crosses it there is blocked.
    fn walled(a: Vec3, b: Vec3) -> bool {
        let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
        if lo > 3.0 || hi < 3.0 || (a.x - b.x).abs() < 1e-6 {
            return true;
        }
        let y = a.y + (b.y - a.y) * (3.0 - a.x) / (b.x - a.x);
        y >= 2.0
    }

    fn detour() -> Vec<Vec3> {
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(6.0, 4.0, 0.0),
            Vec3::new(6.0, 0.0, 0.0),
        ]
    }

    /// A melee approach's path is cut to join the target from the earliest waypoint that sees it, so the creature does not walk a
    /// detour the search left behind: here from the waypoint over the wall, the creature's own place not seeing the target.
    #[test]
    fn a_melee_path_joins_the_target_from_the_earliest_waypoint_that_sees_it() {
        let mut path = detour();
        let target = Vec3::new(7.0, 0.0, 0.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 1.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || 0.0
        ));
        assert_eq!(path, vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.0), target]);
    }

    /// Where the creature itself sees the target too, the path is the straight walk to it.
    #[test]
    fn a_creature_that_sees_the_target_walks_straight_to_it() {
        let mut path = detour();
        let target = Vec3::new(7.0, 0.0, 0.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 5.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || 0.0
        ));
        assert_eq!(path, vec![Vec3::new(0.0, 0.0, 0.0), target]);
    }

    /// A path whose last waypoint does not see the target is left alone, and so is one with no waypoint left to walk to.
    #[test]
    fn a_path_that_cannot_be_cut_is_left_alone() {
        let mut path = detour();
        assert!(!look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            Vec3::new(0.5, 0.0, 0.0),
            LOOK_AHEAD_BUDGET,
            walled,
            || 0.0
        ));
        assert_eq!(path, detour());
        assert!(!look_ahead_approach(
            &mut path,
            4,
            Vec3::ZERO,
            Vec3::new(7.0, 0.0, 0.0),
            LOOK_AHEAD_BUDGET,
            walled,
            || 0.0
        ));
        assert_eq!(path, detour());
    }

    /// The look-ahead stops at its time budget with what it has: past the budget after the first waypoint it tested, the target
    /// is added after it and the earlier waypoints are not tried.
    #[test]
    fn the_look_ahead_keeps_what_it_has_when_the_budget_runs_out() {
        let mut path = detour();
        let target = Vec3::new(7.0, 0.0, 0.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 1.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || 1.0
        ));
        assert_eq!(path.len(), 5);
        assert_eq!(path[4], target);
    }

    fn five() -> Vec<Vec3> {
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(4.0, 5.0, 6.0),
            Vec3::new(7.0, 8.0, 9.0),
            Vec3::new(10.0, 11.0, 12.0),
        ]
    }

    /// `Path::SetWaypointAndTruncate` (0x00A483A0), reached through `LookAheadApproach`: an index inside the path has that
    /// waypoint's three components all set to the value (0x00A483D9-0x00A483E6). Here waypoint 1 is blocked, so the run from
    /// the end starts at 2 and the target is set at 3, the path's 4th of 5.
    #[test]
    fn set_waypoint_and_truncate_sets_all_three_components_of_the_waypoint_at_the_index() {
        let mut path = five();
        let blocked = five()[1];
        let target = Vec3::new(-1.0, -2.0, -3.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            target,
            LOOK_AHEAD_BUDGET,
            |a, _| a != blocked,
            || 0.0
        ));
        assert_eq!(path[3], target);
    }

    /// `Path::SetWaypointAndTruncate` (0x00A483A0) drops every waypoint after the index (RemoveRange(index+1, size) at
    /// 0x00A4841D) and keeps those before it as they were: the creature at its place sees the target, so the next waypoint
    /// (1) becomes it, the three after it go and waypoint 0 stays.
    #[test]
    fn set_waypoint_and_truncate_drops_what_follows_the_index_and_keeps_what_precedes_it() {
        let mut path = five();
        let target = Vec3::new(-1.0, -2.0, -3.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            target,
            LOOK_AHEAD_BUDGET,
            |_, _| true,
            || 0.0
        ));
        assert_eq!(path, vec![five()[0], target]);
    }

    /// `LookAheadApproach` (0x00A62C90) scans from the end and stops at the first blocked waypoint (0x00A62D38 JZ): the target goes
    /// after the earliest of the clear run, here a waypoint past the next one, and the waypoints after it are dropped.
    #[test]
    fn the_look_ahead_stops_at_the_first_blocked_waypoint_from_the_end() {
        let mut path = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.5, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(6.0, 4.0, 0.0),
            Vec3::new(6.0, 0.0, 0.0),
        ];
        let target = Vec3::new(7.0, 0.0, 0.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 5.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || 0.0
        ));
        assert_eq!(
            path,
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.5, 0.0),
                Vec3::new(0.0, 4.0, 0.0),
                target
            ]
        );
    }

    /// `LookAheadApproach` (0x00A62C90): only the last waypoint clear, the index after it is the path's length, and
    /// `SetWaypointAndTruncate` (0x00A483CB JGE to push_back) appends the target, dropping nothing.
    #[test]
    fn the_look_ahead_appends_the_target_where_only_the_last_waypoint_sees_it() {
        let mut path = detour();
        let last = Vec3::new(6.0, 0.0, 0.0);
        let target = Vec3::new(7.0, 0.0, 0.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            target,
            LOOK_AHEAD_BUDGET,
            |a, _| a == last,
            || 0.0
        ));
        let mut expected = detour();
        expected.push(target);
        assert_eq!(path, expected);
    }

    /// `LookAheadApproach` (0x00A62C90) reads its timer after a clear waypoint is kept, and stops once the time is at the budget,
    /// equal included (0x00A62D4C FCOMPP; `TEST AH,0x41; JNP`); under it the scan goes on.
    #[test]
    fn the_look_ahead_stops_at_a_time_equal_to_its_budget() {
        let target = Vec3::new(7.0, 0.0, 0.0);
        let mut path = detour();
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 5.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || LOOK_AHEAD_BUDGET
        ));
        let mut expected = detour();
        expected.push(target);
        assert_eq!(path, expected, "the last waypoint kept, the scan stopped there");
        let mut path = detour();
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::new(0.0, 5.0, 0.0),
            target,
            LOOK_AHEAD_BUDGET,
            walled,
            || LOOK_AHEAD_BUDGET * 0.5
        ));
        assert_eq!(
            path,
            vec![Vec3::new(0.0, 0.0, 0.0), target],
            "under the budget the scan reaches the next waypoint"
        );
    }

    /// `Path::SetWaypointAndTruncate` (0x00A483A0) given an index at the path's end appends the value (push_back at
    /// 0x00A4842F) and keeps every waypoint: the budget is spent after the last waypoint is tried, so the target goes after
    /// it.
    #[test]
    fn set_waypoint_and_truncate_appends_at_the_end_and_keeps_the_path() {
        let mut path = five();
        let target = Vec3::new(-1.0, -2.0, -3.0);
        assert!(look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            target,
            LOOK_AHEAD_BUDGET,
            |_, _| true,
            || 1.0
        ));
        let mut expected = five();
        expected.push(target);
        assert_eq!(path, expected);
    }

    /// `IsGoalFarFromCameraFocus` (0x007C4B80) answers false for a parameter word of 2 or less, the -1 left by
    /// `MovementParameters`' constructor included (signed compare and JLE at 0x007C4B8F), however far the goal is.
    #[test]
    fn is_goal_far_from_camera_focus_is_false_for_a_level_of_2_or_less() {
        let far = Vec3::new(100.0, 0.0, 0.0);
        for level in [2, 1, 0, -1] {
            assert!(
                !goal_far_from_camera_focus(level, far, Some(Vec3::ZERO)),
                "level {level}"
            );
        }
        assert!(goal_far_from_camera_focus(3, far, Some(Vec3::ZERO)));
    }

    /// At a level above 2 the goal is far only strictly past 29 m (the double at 0x00B22B10, FCOMP and TEST AH,0x41 at
    /// 0x007C4BB2-0x007C4BC0): exactly 29 m is not far.
    #[test]
    fn is_goal_far_from_camera_focus_is_strictly_past_29_m() {
        let focus = Some(Vec3::ZERO);
        assert!(!goal_far_from_camera_focus(
            3,
            Vec3::new(FAR_FROM_FOCUS, 0.0, 0.0),
            focus
        ));
        assert!(!goal_far_from_camera_focus(3, Vec3::new(28.0, 0.0, 0.0), focus));
        assert!(goal_far_from_camera_focus(3, Vec3::new(29.5, 0.0, 0.0), focus));
        // Diagonal in the plane: (21, 21) is 29.7 m away, past the threshold though each axis is short of it.
        assert!(goal_far_from_camera_focus(3, Vec3::new(21.0, 21.0, 0.0), focus));
    }

    /// The distance is taken in the plane (`GameModes::DistanceToFocus2D` 0x007C4A10): the goal's height and the focus's
    /// height change nothing.
    #[test]
    fn is_goal_far_from_camera_focus_ignores_height() {
        assert!(!goal_far_from_camera_focus(
            3,
            Vec3::new(10.0, 0.0, 100.0),
            Some(Vec3::ZERO)
        ));
        assert!(!goal_far_from_camera_focus(
            3,
            Vec3::new(10.0, 0.0, 0.0),
            Some(Vec3::new(0.0, 0.0, -100.0))
        ));
        assert!(goal_far_from_camera_focus(
            3,
            Vec3::new(30.0, 0.0, 100.0),
            Some(Vec3::new(0.0, 0.0, 100.0))
        ));
        assert!(goal_far_from_camera_focus(
            3,
            Vec3::new(30.0, 0.0, -50.0),
            Some(Vec3::new(0.0, 0.0, 50.0))
        ));
    }

    /// With no camera rig `DistanceToFocus2D` (0x007C4A10) gives 0, so even a far model's distant goal is not far.
    #[test]
    fn is_goal_far_from_camera_focus_is_false_with_no_rig() {
        assert!(!goal_far_from_camera_focus(3, Vec3::new(1000.0, 1000.0, 0.0), None));
    }

    /// `CCPlaceable::InMeleeReach` (0x0074D0A0): a walker within 1.0 of the centre in 3D is in reach, 1.0 itself too
    /// (0x0074D109), whatever the spot; its height counts.
    #[test]
    fn in_melee_reach_within_the_reach_of_the_centre_in_3d() {
        let centre = Vec3::ZERO;
        let nearer_spot = Vec3::new(0.1, 0.0, 0.0);
        assert!(in_melee_reach(centre, Vec3::new(MELEE_REACH, 0.0, 0.0), nearer_spot));
        assert!(in_melee_reach(centre, Vec3::new(0.0, 0.0, MELEE_REACH), nearer_spot));
        assert!(in_melee_reach(centre, Vec3::new(0.0, 0.5, 0.5), nearer_spot));
        // Flat 0.9 away, but 0.5 up: 1.03 in 3D, beyond.
        assert!(!in_melee_reach(centre, Vec3::new(0.9, 0.0, 0.5), nearer_spot));
        assert!(!in_melee_reach(centre, Vec3::new(1.01, 0.0, 0.0), nearer_spot));
    }

    /// A spot no nearer to the centre than the walker (d2 >= d1, 0x0074D163) is in reach, however far, a tie too.
    #[test]
    fn in_melee_reach_when_the_spot_is_no_nearer_the_centre() {
        let centre = Vec3::new(1.0, 1.0, 0.0);
        let walker = Vec3::new(4.0, 1.0, 0.0);
        assert!(in_melee_reach(centre, walker, Vec3::new(5.0, 1.0, 0.0)));
        assert!(in_melee_reach(centre, walker, Vec3::new(1.0, 4.0, 0.0)));
        assert!(in_melee_reach(centre, walker, Vec3::new(1.0, 1.0, 3.0)));
        assert!(in_melee_reach(
            centre,
            Vec3::new(50.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 60.0)
        ));
        assert!(!in_melee_reach(centre, walker, Vec3::new(1.0, 1.0, 2.9)));
    }

    /// Else the walker strictly under 1e-6 from the spot in 3D (`Vector4f::Distance` 0x004519D0, 0x0074D191) is in reach;
    /// at 1e-6 or more it is not.
    #[test]
    fn in_melee_reach_on_the_spot_strictly_within_a_micron() {
        let centre = Vec3::new(-2.0, 0.0, 0.0);
        let spot = Vec3::ZERO;
        assert!(in_melee_reach(centre, spot, spot));
        assert!(in_melee_reach(centre, Vec3::new(ON_SPOT / 2.0, 0.0, 0.0), spot));
        assert!(!in_melee_reach(centre, Vec3::new(ON_SPOT, 0.0, 0.0), spot));
        assert!(!in_melee_reach(centre, Vec3::new(2.0 * ON_SPOT, 0.0, 0.0), spot));
    }

    /// Beyond the reach, the spot nearer the centre and the walker not on it: not in reach.
    #[test]
    fn in_melee_reach_is_false_beyond_with_a_nearer_spot_not_reached() {
        let centre = Vec3::ZERO;
        let walker = Vec3::new(3.0, 0.0, 0.0);
        assert!(!in_melee_reach(centre, walker, Vec3::new(2.0, 0.0, 0.0)));
        assert!(!in_melee_reach(centre, walker, Vec3::new(2.96, 0.0, 0.0)));
        assert!(!in_melee_reach(centre, walker, Vec3::new(0.0, 0.0, 0.0)));
    }

    /// RequestPath's time limit (0x0073EDEA-0x0073EE44): 3 ms an A* call, twice that over AI level 3 and no more: the factor
    /// `level - 3 + 1` is capped at 2 (the double at 0x00AE7108), so a high level gives no more than level 4.
    #[test]
    fn the_search_limit_is_3_ms_and_6_over_ai_level_3() {
        assert_eq!(super::search_limit(3), 0.003);
        assert_eq!(super::search_limit(4), 0.006);
        assert_eq!(super::search_limit(1), 0.003);
        assert_eq!(super::search_limit(5), 0.006);
        assert_eq!(super::search_limit(10), 0.006);
    }
}

/// An attack's approach to a target beyond reach (#437): what `CSSubActionHandler::ApproachRanged` (sub-action 15, 0x007AA200)
/// and the move update it runs (`CSSubActionHandler::MoveUpdate` 0x007A9130) make of a far target, and the ends the exe gives
/// the walk: arrival in the band with a sight, the sight given up at both personal spaces, the standing counter, the timeout.
/// The walker here is moved by the test along a straight line, as the movement controller would along its path.
#[cfg(test)]
mod approach_tests {
    use crate::ai::movement::{advance_along_path, grown_path_next};
    use crate::game::approach::{Approach, Ranged};
    use crate::game::combat::melee_ring::Stall;
    use crate::math::Vec2;
    use crate::math::Vec3;

    /// `MoveUpdate` 0x007A9130 with a search under way (flag 4, RequestPath 0x0073EA80 answering 2 or 3 each update): the path grows
    /// in place and the walker goes on along it at its speed, keeping the waypoint index it had (`NextWaypoint` 0x00A625E0; only
    /// `AdvanceWaypoint` 0x00A63E10 moves it). A walker that has just landed on a waypoint is not sent back to it: #437's hero stood
    /// pinned on its path's second point for 1.4 s, its speed climbing, while each grown path re-aimed it there.
    #[test]
    fn move_update_walks_on_along_a_path_that_grows_under_it() {
        // Waypoints every 20 cm along -y, a step of 10 cm: the walker lands on each one in turn.
        let points = |n: usize| (0..n).map(|i| Vec2::new(0.0, -0.2 * i as f32)).collect::<Vec<Vec2>>();
        let mut path = points(3);
        let (mut here, mut next, mut previous) = (Vec2::new(0.0, 0.0), 1, Vec2::new(0.0, -1.0));
        let mut standing = 0;
        for update in 0..60 {
            let advance = advance_along_path(here, &path, next, 0.0, 0.1, previous, update == 0);
            // A step that lands a hair short of a waypoint takes the next update to pass it, standing (the follower's own
            // rule); a walker sent back to the waypoint it stands on would stand on every update after.
            standing = if advance.position == here { standing + 1 } else { 0 };
            assert!(standing < 2, "the walker stands on {here:?} at update {update}");
            here = advance.position;
            previous = advance.direction;
            if advance.passed {
                next += 1;
            }
            // The search's next call: two points more.
            path = points(path.len() + 2);
            next = grown_path_next(next, path.len(), 1);
        }
        assert!(here.y < -4.0, "it walked on along the grown path, to {here:?}");
    }

    /// A staff or a bow's Range (bitm_base), the ranged approach's float 0 (`Commands::AttackStart` 0x00742FD0 at 0x0074307E).
    const RANGE: f32 = 45.0;
    /// Both personal spaces, a human's and a wolf's (apr_base PerSpace 0.35 and 0.45): float 1 and the sight cut's floor.
    const SPACES: f32 = 0.8;

    /// Walks a ranged approach from `start` toward a target at the origin, `step` metres an update, the target seen within
    /// `seen_within`; answers where the approach answered 1 (over), or none if it never did within `updates`.
    fn walk_ranged(start: Vec2, step: f32, seen_within: f32, updates: usize) -> Option<Vec2> {
        let target = Vec2::new(0.0, 0.0);
        let mut here = start;
        let mut approach = Approach::new(0.0, None);
        for _ in 0..updates {
            let run = Ranged {
                here,
                target,
                most: RANGE,
                least: SPACES,
                sight: here.distance(target) <= seen_within,
                spaces: SPACES,
                stop_left: 0.0,
            };
            // The goal (PlainApproachGoal 0x007A31C0): the target's place with the least distance toward the walker.
            let toward = Vec2::new(here.x / here.distance(target), here.y / here.distance(target));
            if approach.ranged_over(run, || toward * SPACES) {
                return Some(here);
            }
            let goal = approach.band_goal().expect("a far target gives the walk a goal");
            let left = here.distance(goal);
            let t = (step / left).min(1.0);
            here = Vec2::new(here.x + (goal.x - here.x) * t, here.y + (goal.y - here.y) * t);
        }
        None
    }

    /// `ApproachRanged` 0x007AA200: a target just past the weapon's range is not in reach at the first run (the band test at
    /// 0x007AA43B fails, so no answer 1 at 0x007AA47B), and a target the attacker cannot see keeps it walking: each update in the
    /// band without a sight cuts float 2 by a metre (`MoveUpdate` 0x007A973E) and the walk goes on, until the target is seen.
    /// So the attack ordered on a wolf 45.2 m off behind a rise walks in to where it sees it, as vanilla does.
    #[test]
    fn approach_ranged_walks_in_until_the_target_is_seen() {
        let start = Vec2::new(0.0, 45.16);
        // Seen from 15 m: the approach ends there, not at the range nor where it began.
        let ended = walk_ranged(start, 0.1, 15.0, 10_000).expect("the approach ends");
        let d = ended.distance(Vec2::new(0.0, 0.0));
        assert!(d <= 15.0, "it ends only once the target is seen, at {d} m");
        assert!(d > 13.0, "and as soon as it is, at {d} m");
        // Seen from the start: still out of the band by its 16 cm, so it walks the few centimetres in, then shoots.
        let ended = walk_ranged(start, 0.1, 100.0, 10_000).expect("the approach ends");
        assert!(ended.distance(Vec2::new(0.0, 0.0)) <= RANGE + 0.05);
        assert!(ended.distance(start) < 0.5, "it walks only into the band");
    }

    /// `MoveUpdate` 0x007A973E..0x007A976E: a target never seen is given up only when a cut would take float 2 to both personal
    /// spaces (the -6, turned into the answer 1 by the flags' bit 4): the walker has then come all the way in, never sooner.
    #[test]
    fn move_update_gives_up_the_sight_only_at_the_personal_spaces() {
        let ended = walk_ranged(Vec2::new(0.0, 45.16), 0.1, -1.0, 10_000).expect("the approach is given up");
        let d = ended.distance(Vec2::new(0.0, 0.0));
        assert!(
            d < SPACES + 2.0,
            "it walks in to the target before it gives up, at {d} m"
        );
    }

    /// The approach's other ends (`MoveUpdate` 0x007A9130 at 0x007A97DA..0x007A9830; `ApproachTimedOut` 0x007A2210): a command
    /// with no float 5 (the player's own attack) never times out, and the standing counter fails only a walker whose every
    /// update's step is under 2 cm (0.0004 squared, 0x007A9768) for more than 1 s, doubled out of combat. A walker that walks
    /// is never failed for standing, however long the walk.
    #[test]
    fn a_walking_approach_has_no_end_but_its_arrival() {
        let mut approach = Approach::new(0.0, None);
        for _ in 0..10_000 {
            approach.tick_approach_timer(16);
        }
        assert!(!approach.timed_out(), "no float 5, no timeout");

        let mut walking = Stall::default();
        walking.restart();
        for i in 0..600 {
            // 3 cm each 16 ms update: under 2 m/s.
            assert!(
                !walking.stood(Vec2::new(0.0, i as f32 * 0.03), 16.0, false, 4),
                "a walker never stands"
            );
        }

        let mut standing = Stall::default();
        standing.restart();
        let mut failed_at = None;
        for i in 0..300 {
            if standing.stood(Vec2::new(0.0, i as f32 * 0.01), 16.0, false, 4) {
                failed_at = Some(i as f32 * 16.0);
                break;
            }
        }
        let ms = failed_at.expect("a walker creeping 1 cm an update stands");
        assert!((2000.0..2100.0).contains(&ms), "out of combat after 2 s, at {ms} ms");
    }

    /// `GetTransitionClipId` 0x00A69BA0: `EnterStop` (argument 1) gets the id anim event 0x19 named (+0x60); `StopClipTravelLeft`
    /// and `StopTriggerGuard` (argument 0) get, in mode 8, the stop clip playing (+0x5C), whose travel they measure from time 0
    /// (0x00A69BB9, 0x00A69BC0); the pause is none (0x00A69BC8); the global or the strafing byte switch it off (0x00A69BA8, 0x00A69BAD).
    #[test]
    fn get_transition_clip_id_names_the_playing_stop_clip_for_the_travel_queries() {
        use crate::ai::movement::{ANIM_MODE_STOP, get_transition_clip_id};
        // Entering: the named id only.
        assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, 4), 4);
        // The travel queries while a stop plays: the playing clip, not the (cleared) named one.
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 0), 7);
        // Another mode, or nothing playing: the named id.
        assert_eq!(get_transition_clip_id(true, false, false, 2, 7, 4), 4);
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 4), 4);
        // The pause is none, either way it was chosen.
        assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 1, 0), 0);
        assert_eq!(get_transition_clip_id(true, false, true, 0, 0, 1), 0);
        // Switched off.
        assert_eq!(get_transition_clip_id(false, false, false, ANIM_MODE_STOP, 7, 4), 0);
        assert_eq!(get_transition_clip_id(true, true, false, ANIM_MODE_STOP, 7, 4), 0);
    }

    /// The tests of the combat state (`MoveUpdate` 0x007A9130's run, 0x007A9397: the first dword non-zero; its standing limit,
    /// 0x007A9818-0x007A9829: that and the byte +0xCFC; `IsInCombat` 0x006A2580, `GetMovementMode` 0x00745250: the dword equal to 1).
    #[test]
    fn the_combat_state_is_tested_as_each_exe_function_tests_it() {
        use crate::game::approach::{fighting, is_in_combat, quick_stall};
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        assert!(!fighting(&w, c) && !is_in_combat(&w, c) && !quick_stall(&w, c));
        /// Fixture: a combat state other than 1, set for the run and the limit, and no `IsInCombat`.
        const OTHER_COMBAT_STATE: i32 = 2;
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(
                OTHER_COMBAT_STATE,
            ));
        assert!(fighting(&w, c));
        assert!(!is_in_combat(&w, c));
        assert!(
            quick_stall(&w, c),
            "before the host has said, every creature is flagged"
        );
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(is_in_combat(&w, c));
        // The limit needs the byte +0xCFC as well: a creature the host did not flag has the doubled limit.
        w.slice.set_flagged([]);
        assert!(fighting(&w, c) && !quick_stall(&w, c));
        w.slice.set_flagged([c]);
        assert!(quick_stall(&w, c));
    }

    /// `IsInCombat` (0x006A2580, CMP [[+0xC60]],1 / SETZ): a creature whose combat state is 1 is in combat.
    #[test]
    fn is_in_combat_holds_for_a_combat_state_of_one() {
        use crate::game::approach::is_in_combat;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(is_in_combat(&w, c));
    }

    /// `IsInCombat` (0x006A2580): equality with 1, not a non-zero test; no state at all reads as 0.
    #[test]
    fn is_in_combat_is_the_state_equal_to_one_not_merely_set() {
        use crate::game::approach::is_in_combat;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        assert!(!is_in_combat(&w, c), "no state is 0");
        for state in [0, 2, 3, -1] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(state));
            assert!(!is_in_combat(&w, c), "state {state}");
        }
    }

    /// `IsInCombat` (0x006A2580) only reads: the combat state is as it was after asking.
    #[test]
    fn is_in_combat_leaves_the_combat_state_alone() {
        use crate::game::approach::is_in_combat;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        for state in [0, 1, 2] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(state));
            let first = is_in_combat(&w, c);
            assert_eq!(
                crate::test_support::creature_data(w.get(c).unwrap())
                    .combat
                    .state()
                    .script_value(),
                state
            );
            assert_eq!(is_in_combat(&w, c), first);
        }
    }

    /// `CCPlaceable::InMeleeReach` (0x0074D0A0) as slot 33's arrival of a use: not for a door (+0x638 is 1, 0x007AA893), whose walk
    /// ends by the band alone; for any other placeable the walker within 1.0 of its centre, or no farther than the spot, has arrived.
    #[test]
    fn a_use_arrives_by_in_melee_reach_unless_the_placeable_is_a_door() {
        use crate::game::approach::{reach_asked, use_arrived};
        use crate::world::state::object::ObjectType;
        let (mut w, area) = crate::test_support::world();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(0.0, 0.0, 0.0));
        /// Fixture: a place on the chest's x axis inside the 1.0 reach.
        const INSIDE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
        /// Fixture: a place on the chest's x axis beyond the reach.
        const BEYOND: Vec3 = Vec3::new(2.0, 0.0, 0.0);
        /// Fixture: a spot on the chest's x axis nearer than BEYOND.
        const NEARER_SPOT: Vec3 = Vec3::new(1.5, 0.0, 0.0);
        /// Fixture: a spot on the chest's x axis farther than any walker here.
        const FAR_SPOT: Vec3 = Vec3::new(3.0, 0.0, 0.0);
        assert!(use_arrived(&w, chest, INSIDE, FAR_SPOT));
        assert!(!use_arrived(&w, chest, BEYOND, NEARER_SPOT));
        assert!(use_arrived(&w, chest, NEARER_SPOT, BEYOND));
        // In 3-D: a walker 2 m above is no nearer than the spot on the ground at 1.5.
        /// Fixture: a walker 2 m above the chest.
        const ABOVE: Vec3 = Vec3::new(0.0, 0.0, 2.0);
        assert!(!use_arrived(&w, chest, ABOVE, NEARER_SPOT));
        assert!(reach_asked(&w, true, chest));
        if let Some(h) = w.get_mut(chest).unwrap().placeable.as_mut() {
            h.base_type = Some(1);
        }
        assert!(!use_arrived(&w, chest, INSIDE, FAR_SPOT));
        assert!(!reach_asked(&w, true, chest));
        assert!(reach_asked(&w, false, chest), "the first run always asks");
    }

    /// `ApproachMelee` (0x007AA560) at 0x007AA89A..0x007AA89E: a later run asks slot 33 only of a target whose placeable cast
    /// (slot 0x24) is not null. A waypoint, whose spot is its own place, is not asked however near the walker is: its walk ends
    /// by the band alone.
    #[test]
    fn approach_melee_0x007aa560_a_later_run_asks_slot_33_of_a_placeable_only() {
        use crate::world::state::object::ObjectType;
        let (mut w, area) = crate::test_support::world();
        let near = Vec3::new(0.5, 0.0, 0.0);
        let waypoint = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        assert!(!crate::game::approach::use_arrived(&w, waypoint, near, Vec3::ZERO));
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        assert!(crate::game::approach::use_arrived(&w, chest, near, Vec3::ZERO));
    }

    /// `CCArea::ObjectsNearCreature` (0x0073F0E0): the creatures come in the area's k-d tree's walk order (`SpatialQueryNode`
    /// 0x00685B50 over `BuildCreatureTreeNode` 0x00685D20's tree), nearer side of each branch first, not by id.
    #[test]
    fn creatures_in_the_way_come_in_the_trees_walk_order() {
        let (mut w, area) = crate::test_support::world();
        /// Fixture: how far either side of the mover the neighbours stand on x.
        const APART: f32 = 0.9;
        let west = crate::test_support::creature(&mut w, area, 1, Vec3::new(-APART, 0.0, 0.0));
        let me = crate::test_support::creature(&mut w, area, 1, Vec3::new(0.0, 0.0, 0.0));
        let east = crate::test_support::creature(&mut w, area, 1, Vec3::new(APART, 0.0, 0.0));
        for c in [west, me, east] {
            w.activity_mut(c).unwrap().active = true;
        }
        let see = |_: &crate::world::World, _: u32, _: u32| true;
        crate::world::area::creature_tree::rebuild_creature_trees(&mut w, &see, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let f = crate::scripting::delivery::functions(&mut w);
        // The root splits x at -0.9 (the left tail), the query centre is past it: the right side first, whose y split puts the
        // centre's own leaf, then the east one; the west leaf last. By id it would be west, east.
        let order: Vec<u32> = crate::ai::in_way::near(f.game.world, f.game.tables(), me, &see)
            .iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(order, vec![east, west]);
    }
}
