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
/// TurnToward: commands.md; `Commands::TurnStart` 0x00742200 adds sub-action 42 with the command's data), done once faced: at
/// once for a creature that faces the way already, the command then over at its owner's next step. Its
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
        }
        // Faced already: the turn answers 1 on its first run (0x007A52D3), which the step that starts the command gives it
        // (`RunCurrentCommand` 0x0073CB60 follows `StartNextCommand` in `StepCommands` 0x0073D320): the command has nothing
        // left to run and ends with success at its owner's next step.
        TurnRun::Done => cx.f.world.complete(object, crate::game::commands::SUCCESSFUL),
        TurnRun::Turning => {
            w.turning = Some(target);
            w.turn_toward_update(drawn, target, update_ms as i32);
            c.moving = true;
            w.running = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::{CommandData, Location, MOVE_TO_LOCATION, SUCCESSFUL, TURN, command_turn};
    use crate::math::Vec3;
    use crate::scripting::commands::names::COMMAND_TURN;
    use crate::scripting::value::Value::Float as F;

    /// A script facing a quarter turn away from the way a new creature faces.
    const QUARTER: f32 = 90.0;

    /// The way CommandTurn's facing asks the creature to face.
    fn way(facing: f32) -> Vec3 {
        command_turn(facing).vectors[0]
    }

    /// `AddCommand(c, CommandTurn(facing))`.
    fn turn(s: &mut Stage, c: u32, facing: f32) {
        let command = s.cmd(c, COMMAND_TURN, &[F(facing)]).remove(0);
        s.give(c, &command);
    }

    /// A turn to the way the creature faces already is done on its first run, before anything is asked of the movement
    /// controller (0x007A52D3), and that run comes in the step that starts the command (`RunCurrentCommand` 0x0073CB60
    /// follows `StartNextCommand` in `StepCommands` 0x0073D320): the command is over, with success, at its owner's next
    /// step; no way was handed to the controller and the creature faces as it did.
    #[test]
    fn a_turn_to_the_way_already_faced_asks_nothing_of_the_controller_and_is_over_at_the_next_step() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        let way = way(QUARTER);
        s.bodies.get_mut(&c).unwrap().controller.orientation = way;
        turn(&mut s, c, QUARTER);
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), TURN, "under way for the step that started it");
        assert_eq!(s.bodies[&c].controller.turning, None);
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), 0);
        assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
        assert_eq!(s.bodies[&c].controller.orientation, way);
    }

    /// The turn that ends a move to a place with a facing (sub-action 42 behind the walk's 14, `MoveToLocationStart`
    /// 0x00745630) is run in the step the walk ends in, with the time the walk left (0x0073CB60), and answers 1 at once
    /// for a creature that faces the place's way already (0x007A52D3): a move by a creature that stands at the place
    /// and faces its way is over, with success, at its owner's next step.
    #[test]
    fn a_move_that_arrives_facing_its_places_way_is_over_at_the_next_step() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        let faces = s.bodies[&c].controller.orientation;
        let here = Location {
            area: s.area,
            position: Vec3::ZERO,
            facing: faces.to_angle(),
            orientation: Some(faces),
        };
        s.w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                location: Some(here),
                ..CommandData::default()
            },
        );
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), MOVE_TO_LOCATION, "under way for the step that started it");
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), 0);
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    }
}
