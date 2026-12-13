//! Attack command construction, movement into reach, and turning to face the target.

use super::super::{AttackOrder, NO_SPACE};
use super::{AttackHost, fail};
use crate::game::Game;
use crate::game::approach::{Approach, Ranged};
use crate::game::carrier::turn_to_face;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::commands::{SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT};
use crate::math::Vec3;
use crate::world::World;

/// The approach's step (sub-action 4 or 15): the order and the walk's own state, whose countdown the creature's update
/// ticks (+0xCEC, `CCCreature::TickApproachTimer` 0x006A2D10).
#[derive(Clone)]
pub struct AttackApproach {
    pub order: AttackOrder,
    pub approach: Approach,
}

impl std::fmt::Debug for AttackApproach {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("AttackApproach")
            .field("order", &self.order)
            .field("begun", &self.approach.begun)
            .finish()
    }
}

impl AttackApproach {
    /// The exe's type of the step: 15 for a ranged weapon's approach, else 4.
    pub fn number(&self) -> u32 {
        if self.order.ranged.is_some() {
            SUBACTION_APPROACH_OBJECT
        } else {
            SUBACTION_APPROACH_MELEE
        }
    }
}

/// The steps `Commands::AttackStart` (0x00742FD0) adds for its order: the approach (4 or 15) with its timeout the
/// command's float 5, and the preparation (50), each with byte 0 (`PUSH 0` at 0x00743134, 0x007431D4, 0x0074322B).
pub(crate) fn attack_steps(order: AttackOrder, timeout: Option<f32>, now: f32) -> Vec<Entry> {
    vec![
        Entry::giving_way(SubAction::AttackApproach(Box::new(AttackApproach {
            order,
            approach: Approach::new(now, timeout),
        }))),
        Entry::giving_way(SubAction::AttackPrepare(order)),
    ]
}

/// Where the target stands, none where it is gone or dead: COMMAND_FAILED_TARGET_DESTROYED for every step of the
/// attack.
fn target_place(world: &World, target: u32) -> Option<Vec3> {
    world
        .place(target)
        .filter(|_| !world.creature_dead(target))
        .map(|o| o.position)
}

/// One run of the approach (sub-action 15, `ApproachRanged` 0x007AA200, for a ranged weapon: in range when the target
/// is within its Range, else a walk toward it; sub-action 4, `ApproachMelee` 0x007AA560, else: the target asked for the
/// attacker's place on its melee ring on every run, claiming it, -5 where the ring has no room; in reach is
/// InMeleeReach, the centres within both spaces and 1.2 m and the attacker within 1.25 m of the place; else it walks to
/// the place, found again as the goal moves). Done at the arrival, the attacker stopped (`StopMovement`), so the turn
/// can begin from idle.
pub fn approach_run(f: &mut Game<'_>, host: &mut dyn AttackHost, object: u32, step: &mut AttackApproach) -> Answer {
    let AttackOrder { target, ranged, spaces } = step.order;
    // StopClipTravelLeft (0x00A636B0), for the approach's goal tests.
    let stop_left = host.stop_left(f.world, object);
    let Some(there) = target_place(f.world, target) else {
        return fail(host, object, crate::game::combat::attack::TARGET_DESTROYED);
    };
    // `ApproachTargetValid` (0x007A59C0), which both approaches open with on every run (0x007AA28B, and ApproachMelee's
    // call with distance 0.0): a target in another area, or the attacker itself, is -7 too.
    if crate::game::approach::elsewhere_or_itself(f.world, object, target) {
        return fail(host, object, crate::game::combat::attack::TARGET_DESTROYED);
    }
    let here = host.here();
    // The approach's first run (flag 0 clear) that does not answer 1 at once draws on the move:
    // `SetWeaponState(creature, int 2 = 1, overlay 1)` (0x007A4F90; ApproachMelee at 0x007AA76E after `InMeleeReach`
    // failed at 0x007AA74D `JZ`, ApproachRanged after its band-and-sight test, before `CheckModalAbilities` and the
    // goal), whatever the move update then finds.
    let first_run = !step.approach.begun;
    let (arrived, goal, draws) = if let Some(range) = ranged {
        // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the level's
        // collision. In the band without one the stop distance is cut by 1 m an update and the walk goes on; once a cut
        // would bring it to both spaces the walk is given up as an arrival: the move update 0x007A9130, called by
        // sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when the flags' bit 4 is set (0x007A973E,
        // 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach answers 1 and the attack goes on to its
        // turn and its shot step, which tests the sight again. A creature target: the eye-to-eye ray (mask 0x24,
        // creatures not blocking); a placeable: the placeable branch's ray (mask 4), from the attacker's eye to its
        // place.
        let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
        let sight = host.shot_sight(ray, target);
        // Floats 0 and 1 are the range and both spaces (float 2 = their difference); the band is about the goal, the
        // target's place with `spaces` toward the walker (0x007A6CA0), so a straight approach stops `range` from it.
        let run = Ranged {
            here: here.xy(),
            target: there.xy(),
            most: range,
            least: spaces,
            sight,
            spaces,
            stop_left,
        };
        let arrived = step
            .approach
            .ranged_over(run, || host.ranged_goal(f, object, here.xy(), there, range, spaces));
        // The first run's immediate answer 1 (0x007AA47B) leaves no band chosen.
        let draws = first_run && step.approach.band.is_some();
        (arrived, step.approach.band_goal().unwrap_or(there.xy()), draws)
    } else {
        // The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0 over the walk
        // grid, its own stamp lifted): none where the ring has no room.
        let Some(place) = crate::game::combat::melee_ring::melee_place(f.world, f.tables, object, target) else {
            return fail(host, object, NO_SPACE);
        };
        // A later run of `ApproachMelee` (flag 0 set: `GetFlag(0)`, 0x007AA684 `JNZ 0x007aa86d`) fails -8 for a
        // creature whose effects forbid its movement (0x007AA870 `CALL GetEffectsFlags`, 0x007AA875 `TEST AL, 0x1`,
        // 0x007AA877 `JZ`, 0x007AA879 `MOV EAX, 0xfffffff8`), after the ring's place is asked (0x007AA64E);
        // `ApproachRanged` has no such test.
        if step.approach.begun && crate::game::combat::attack::swing::movement_disabled(f.world, f.tables, object) {
            return fail(host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
        }
        // Slot 33 (InMeleeReach) is asked at the first run alone of a creature (0x007AA749; the later runs ask it only
        // of a target that is no creature, 0x007AA893, whose approach is the walk to its spot: `step::attack`'s start);
        // a creature's approach ends by the band of its goal (the move update's WithinBand of vector 1, 0x007A9130: the
        // place as last chosen, which a drift within the band's slack leaves as it was).
        // InMeleeReach is only the early way out (0x007AA749 on the first run, 0x007AA8CF before each re-path): a
        // wolf's place (0.6 of its `MeleeRingOffset` 0.4 in the stand radius) lies outside InMeleeReach by design, and
        // the swing's InStrikingReach, a metre wider, lets the blow land from there (DAOLib dev/TURN_BASED.md).
        let goal = step.approach.melee_goal(here.xy(), place, stop_left);
        // Check `InMeleeReach` on the first run (`0x007AA749`), before a re-path when the ring goal
        // moves (`0x007AA8CF`), or when blocked/stalled while already within striking reach so a
        // crowded ally cannot livelock a melee attacker right beside its target.
        let check_reach = !step.approach.begun
            || step.approach.goal.is_none_or(|prev| prev != goal)
            || step.approach.stall.is_stalling();
        let in_reach =
            check_reach && crate::game::combat::melee_ring::in_melee_reach(f.world, f.tables, object, target, place);
        let arrived = in_reach || crate::game::combat::melee_ring::on_place(here.xy(), goal);
        (arrived, place, first_run && !in_reach)
    };
    if draws {
        // `SetWeaponState(creature, 1, overlay 1)` (0x007A4F90): weapons not drawn are drawn over the legs (row 108 at
        // a 3.0 blend), or with no such clip the combat trees taken at once; drawn, its guards.
        host.overlay_stance(f.world, object, true);
    }
    if arrived {
        host.stop_movement();
        return Answer::Done;
    }
    // The approach's walk: a melee approach runs on a long path (flag 1 set), a ranged one only in combat
    // (`Commands::AttackStart` 0x00742FD0). A melee attack's approach is `ApproachMelee` (sub-action 4), its look-ahead
    // only toward a creature.
    let melee = ranged.is_none();
    let look_ahead = melee
        && f.world
            .get(target)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    match host.walk(f, &mut step.approach, object, goal, look_ahead, stop_left, melee) {
        Some(status) => fail(host, object, status),
        None => Answer::GoingOn,
    }
}

/// One run of the turn to face the target (sub-action 39, `TurnToObject` 0x007A69E0 through `TurnToward` 0x007A51F0,
/// [`turn_to_face`], the same turn a use's is): its goal the target's position for a ranged weapon, else its strike
/// point as seen from the attacker ([`crate::game::combat::attack::turn_toward::turn_goal`], none failing -1); each run
/// gives the movement controller the way to the target where it now is, so the turn follows a moving target, made unit
/// first (0x007A6AB5); going on while the angle is over a degree, -8 with the effects' bit 2.
pub fn turn_run(
    f: &mut Game<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    order: AttackOrder,
    turning: &mut bool,
) -> Answer {
    if target_place(f.world, order.target).is_none() {
        return fail(host, object, crate::game::combat::attack::TARGET_DESTROYED);
    }
    let Some(goal) = crate::game::combat::attack::turn_toward::turn_goal(f, object, order.target) else {
        return fail(host, object, crate::game::combat::attack::FAILED);
    };
    let way = crate::game::combat::attack::turn_toward::turn_to_object_way(goal, host.here());
    match turn_to_face(f, host, object, way, turning) {
        TurnRun::Disabled => fail(host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED),
        TurnRun::Turning => Answer::GoingOn,
        TurnRun::Done => Answer::Done,
    }
}
