//! The turn to face an object, an attack's and a use's.

use crate::game::Game;
use crate::game::carrier::{CarrierHost, turn_to_face};
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::attack::turn_toward::TurnRun;

/// One run of the turn to face an object (sub-action 39, `TurnToObject` 0x007A69E0 through `TurnToward` 0x007A51F0,
/// [`turn_to_face`]), an attack's and a use's alike: its goal the target's position for a ranged weapon, else its strike
/// point as seen from the turner ([`crate::game::combat::attack::turn_toward::turn_goal`]); -1 for a turner that is no
/// living creature or a target no object answers (CSSubActionHandler.cpp:2357-2385), with no test of the target's
/// death, which is the approach's (`ApproachTargetValid` 0x007A59C0) alone. Each run gives the movement controller the
/// way to the target where it now is, so the turn follows a moving target, made unit first (0x007A6AB5); going on while
/// the angle is over a degree, -8 with the effects' bit 2.
pub fn turn_run<H: CarrierHost + ?Sized>(
    f: &mut Game<'_>,
    host: &mut H,
    object: u32,
    target: u32,
    turning: &mut bool,
) -> Answer {
    let Some(goal) = crate::game::combat::attack::turn_toward::turn_goal(f, object, target) else {
        return Answer::Failed(crate::game::combat::attack::FAILED);
    };
    let way = crate::game::combat::attack::turn_toward::turn_to_object_way(goal, host.here());
    match turn_to_face(f, host, object, way, turning) {
        TurnRun::Disabled => Answer::Failed(crate::game::combat::attack::turn_toward::TURN_DISABLED),
        TurnRun::Turning => Answer::GoingOn,
        TurnRun::Done => Answer::Done,
    }
}
