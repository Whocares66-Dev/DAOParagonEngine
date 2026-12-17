//! The attack's turn to face its target.

use super::super::AttackOrder;
use super::{AttackHost, fail};
use crate::game::Game;
use crate::game::carrier::turn_to_face;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::math::Vec3;
use crate::world::World;

/// Where the target stands, none where it is gone or dead: COMMAND_FAILED_TARGET_DESTROYED for every step of the
/// attack.
fn target_place(world: &World, target: u32) -> Option<Vec3> {
    world
        .place(target)
        .filter(|_| !world.creature_dead(target))
        .map(|o| o.position)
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
