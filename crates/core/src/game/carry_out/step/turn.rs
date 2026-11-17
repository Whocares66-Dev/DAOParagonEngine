//! `CSSubActionHandler::TurnToward` as the command step runs it, and the turn to a facing.

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::commands::CommandData;
use crate::math::Vec3;
use crate::scripting::commands::Functions;

/// One run of `CSSubActionHandler::TurnToward` (0x007A51F0, [`crate::game::combat::attack::turn_toward::turn_toward_run`]) for a command's own turn from the
/// creature's `orientation` toward `way`.
pub(super) fn turn_run(f: &mut Functions<'_>, object: u32, orientation: Vec3, way: Vec3) -> TurnRun {
    crate::game::combat::attack::turn_toward::turn_toward_run(f, object, way, orientation.to_angle())
}

/// A turn to a facing (the game's degrees, as GetFacing gives them): turned toward at the mover's rate (sub-action 42,
/// TurnToward: commands.md; `Commands::TurnStart` 0x00742200 adds sub-action 42 with the command's data), done once faced. Its
/// end (`Commands::TurnEnd` 0x00746E10) zeroes the controller's desired facing and sets its state 0 before the shared end: the
/// walker's own stop when the turn is done. The standing turn, its clip over 30 degrees out of combat, is the movement
/// controller's (state 4).
pub(super) fn begin_turn<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    update_ms: f32,
) {
    let object = cx.object;
    // CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the engine's.
    let target = crate::game::carry_out::turn_to(command);
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
    let (c, w) = host.parts();
    // Sub-action 42's first run (`TurnToward` 0x007A51F0, `turn_run`): done within a degree, -8 over it disabled.
    match turn_run(cx.f, object, w.orientation, target) {
        TurnRun::Disabled => {
            cx.f.world
                .complete(object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
            return;
        }
        TurnRun::Done => {}
        TurnRun::Turning => {
            w.turning = Some(target);
            w.turn_toward_update(drawn, target, update_ms as i32);
        }
    }
    c.moving = true;
    w.running = false;
}
