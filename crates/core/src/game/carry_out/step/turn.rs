//! A creature turns where it stands to face a way.
//!
//! This is the whole of the turn command (a script's CommandTurn) and the step after a walk in other commands: a move
//! to a place with a facing, a talk's walk to the spot before its listener, an interaction's walk to its spot or its
//! partner. The creature does not snap round. Its movement controller turns it at its own rate, and the step waits until
//! the creature is within a degree of the way.
//!
//! What this holds: [`Turning`], the step's data (what it turns toward and whether its first run asked the controller).
//! A turn under way is the way its creature's movement controller was asked to face (`MovementController::turning`).
//!
//! What happens, in order ([`run`], once in each of the creature's command steps while the turn lasts):
//! 1. the way is taken: the step's facing, or the way from the creature to its point or to its object (gone: -1);
//! 2. the angle between the creature's facing and the way is measured;
//! 3. a turn starting within a degree is done, and nothing is asked of the controller;
//! 4. over a degree, a creature whose effects forbid it to turn fails its command (-8);
//! 5. else the controller is handed the way: it turns the creature in the creature's own update while the creature is
//!    drawn, and inside this run where it is not;
//! 6. a turn under way that is now within a degree lets the way go and is done.
//!
//! In the exe: `CSSubActionHandler::TurnToward` 0x007A51F0, the handler behind the sub-actions 39 (`TurnToObject`
//! 0x007A69E0), 40 (`TurnToPoint` 0x007A6AF0) and 42 (`Turn` 0x007A6BA0), whose flag 0 is [`Turning::begun`];
//! `Commands::TurnStart` 0x00742200, which adds 42 with the command's way; `Commands::TurnEnd` 0x00746E10, the command's
//! end, which is `MovementController::turn_end`.

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::turn_toward::TURN_DISABLED;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::combat::attack::turn_toward::turn_toward_run;
use crate::game::combat::attack::turn_toward::{turn_goal, turn_to_object_way, turn_to_point_way};
use crate::game::commands::CommandData;
use crate::game::commands::Subaction;
use crate::game::commands::{SUBACTION_TURN_OBJECT, SUBACTION_TURN_POINT};
use crate::math::Vec3;

/// Sub-action 42's type, the turn to a facing (`TurnStart` 0x00742200; a move to a location's last step too).
pub const SUBACTION_TURN_FACING: u32 = 42;

/// What a turn turns toward, by its sub-action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Toward {
    /// Sub-action 42: a way, its vector 0 (`Turn` 0x007A6BA0: `TurnToward(owner, data, vector 0, -1, 1)` at 0x007A6BF4).
    Facing(Vec3),
    /// Sub-action 40: a point, its vector 0, the way to it from where the creature stands taken at each run
    /// ([`turn_to_point_way`]).
    Point(Vec3),
    /// Sub-action 39: an object, its object 0, the way to its turn goal taken at each run ([`turn_goal`],
    /// [`turn_to_object_way`]).
    Object(u32),
}

/// A turn step's data: what it turns toward, and its flag 0, set by the first run that finds the angle over a degree
/// (0x007A52DD), after which the controller holds the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turning {
    pub toward: Toward,
    pub begun: bool,
}

impl Turning {
    /// A turn toward `toward`, not yet begun.
    pub fn new(toward: Toward) -> Self {
        Self { toward, begun: false }
    }

    /// A turn to a facing (sub-action 42).
    pub fn facing(way: Vec3) -> Self {
        Self::new(Toward::Facing(way))
    }

    /// The exe's type of this turn (39, 40 or 42).
    pub fn number(&self) -> u32 {
        match self.toward {
            Toward::Facing(_) => SUBACTION_TURN_FACING,
            Toward::Point(_) => SUBACTION_TURN_POINT,
            Toward::Object(_) => SUBACTION_TURN_OBJECT,
        }
    }

    /// The data a save writes: vector 0 the way or the point, or object 0 the object; flag 0.
    pub(in crate::game::carry_out) fn write(&self, record: &mut Subaction) {
        match self.toward {
            Toward::Facing(v) | Toward::Point(v) => record.vectors = vec![v],
            Toward::Object(o) => record.objects = vec![o],
        }
        record.flags = vec![self.begun];
    }

    /// The turn a save's record of `kind` holds; none for a type that is no turn.
    pub(in crate::game::carry_out) fn read(kind: u32, record: &Subaction) -> Option<Self> {
        let vector = record.vectors.first().copied().unwrap_or_default();
        let toward = match kind {
            SUBACTION_TURN_FACING => Toward::Facing(vector),
            SUBACTION_TURN_POINT => Toward::Point(vector),
            SUBACTION_TURN_OBJECT => Toward::Object(
                record
                    .objects
                    .first()
                    .copied()
                    .unwrap_or(crate::scripting::value::OBJECT_INVALID),
            ),
            _ => return None,
        };
        Some(Self {
            toward,
            begun: record.flags.first().copied().unwrap_or(false),
        })
    }
}

/// The turn command's start (`Commands::TurnStart` 0x00742200): the turn toward the command's way (sub-action 42,
/// 0x00742259), byte 0. CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the
/// engine's.
pub(in crate::game::carry_out) fn turn_start(command: &CommandData) -> Vec<Entry> {
    let way = crate::game::carry_out::turn_to(command);
    vec![Entry::giving_way(SubAction::Turn(Turning::facing(way)))]
}

/// One run of a turn step (`CSSubActionHandler::TurnToward` 0x007A51F0 behind 39, 40 or 42), the order the file's head
/// gives: done within a degree, -8 for a creature forbidden to turn, else going on with the controller turning. A turn
/// to an object gone, or of an owner that is no live creature, fails with -1 (`TurnToObject` 0x007A69E0 at 0x007A6A44).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, turning: &mut Turning) -> Answer {
    let object = cx.object;
    let here = host.here();
    let way = match turning.toward {
        Toward::Facing(way) => way,
        Toward::Point(point) => turn_to_point_way(point, here),
        Toward::Object(target) => match turn_goal(cx.f, object, target) {
            Some(goal) => turn_to_object_way(goal, here),
            None => return Answer::Failed(FAILED),
        },
    };
    let turn = if turning.begun { Turn::UnderWay } else { Turn::Starting };
    match turn_toward(cx, host, way, turn) {
        TurnRun::Disabled => Answer::Failed(TURN_DISABLED),
        TurnRun::Done => Answer::Done,
        TurnRun::Turning => {
            turning.begun = true;
            host.parts().1.running = false;
            Answer::GoingOn
        }
    }
}

/// How far a turn has come when a run of it begins: the sub-action's flag 0, which the first run that finds the angle over
/// a degree sets (0x007A52DD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    /// No run has asked the movement controller for the way yet.
    Starting,
    /// The movement controller holds the way (`MovementController::turning`) and is turning to it.
    UnderWay,
}

/// One run of a turn toward `way` (`CSSubActionHandler::TurnToward` 0x007A51F0) on the creature's movement controller.
///
/// A turn starting that finds the creature within a degree of the way is done before anything is asked of the controller
/// (0x007A52D3). Over a degree with the effects' bit 2 the answer is the failure -8, the controller left as it was
/// (0x007A5301). Else the controller is given the way (`SetDesiredFacing` 0x00A638B0 at 0x007A5336) and, for a creature not
/// drawn, stepped once in this run (0x007A534A to 0x007A53E2). A turn under way that is now within a degree gets that step
/// too, then its way is let go (0x007A53FC) and it is done.
fn turn_toward<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, way: Vec3, turn: Turn) -> TurnRun {
    let object = cx.object;
    let facing = host.parts().1.orientation.to_angle();
    let run = turn_toward_run(cx.f, object, way, facing);
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
    let ms = cx.update_ms as i32;
    let w = host.parts().1;
    match (run, turn) {
        (TurnRun::Disabled, _) | (TurnRun::Done, Turn::Starting) => {}
        (TurnRun::Done, Turn::UnderWay) => {
            w.turn_toward_update(drawn, way, ms);
            w.turning = None;
        }
        (TurnRun::Turning, _) => {
            w.turning = Some(way);
            w.turn_toward_update(drawn, way, ms);
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use crate::game::combat::attack::turn_toward::{FLAG_TURN_DISABLED, TURN_DISABLED, TURN_TOWARD_DONE};
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::{CommandData, Location, MOVE_TO_LOCATION, SUCCESSFUL, TURN, command_turn};
    use crate::game::effects::EffectData;
    use crate::math::Vec3;
    use crate::scripting::commands::names::COMMAND_TURN;
    use crate::scripting::value::Value::Float as F;

    /// A script facing a quarter turn away from the way a new creature faces.
    const QUARTER: f32 = 90.0;
    /// The most frames a test waits for a turn's end.
    const MOST_FRAMES: usize = 200;

    /// The way CommandTurn's facing asks the creature to face.
    fn way(facing: f32) -> Vec3 {
        command_turn(facing).vectors[0]
    }

    /// `AddCommand(c, CommandTurn(facing))`.
    fn turn(s: &mut Stage, c: u32, facing: f32) {
        let command = s.cmd(c, COMMAND_TURN, &[F(facing)]).remove(0);
        s.give(c, &command);
    }

    /// The degrees between the way the creature faces and `way`.
    fn off(s: &Stage, c: u32, way: Vec3) -> f32 {
        s.bodies[&c].controller.orientation.angle_between_unit_degrees(way)
    }

    /// A creature not drawn is turned by the turn's own runs (the controller's step inside the handler, 0x007A534A to
    /// 0x007A53E2), with no update of its own to do it: the runs bring it round at the controller's rate, and once it is
    /// within a degree the turn answers 1 and the command ends with success.
    #[test]
    fn a_creature_not_drawn_is_brought_round_by_the_turns_own_runs_and_its_command_ends_with_success() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        // Hidden: `CCCreature::SetVisible` stores its argument in the controller's drawn byte (0x006AA8E2).
        crate::world::objects::scene::set_visible(&mut s.w, c, false, 0.0, 0.0);
        let way = way(QUARTER);
        assert!(off(&s, c, way) > TURN_TOWARD_DONE);
        turn(&mut s, c, QUARTER);
        s.frame(FRAME_MS);
        for _ in 0..MOST_FRAMES {
            if s.current(c) == 0 {
                break;
            }
            s.frame(FRAME_MS);
        }
        assert!(off(&s, c, way) <= TURN_TOWARD_DONE);
        assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
    }

    /// A drawn creature is turned by its own update, not by the turn's run (the handler steps the controller only where
    /// the controller's drawn byte is clear, 0x007A534A): the run hands the controller the way and leaves the facing as it
    /// is, and the command goes on until the creature's update has brought it round.
    #[test]
    fn a_drawn_creatures_turn_hands_its_controller_the_way_and_leaves_the_turning_to_its_update() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        let way = way(QUARTER);
        let before = off(&s, c, way);
        turn(&mut s, c, QUARTER);
        s.frames(3);
        assert_eq!(s.bodies[&c].controller.turning, Some(way));
        assert_eq!(off(&s, c, way), before);
        assert_eq!(s.current(c), TURN);
    }

    /// Over a degree, a creature whose effects forbid it to turn fails (0x007A5301): the command ends with -8 and the
    /// creature faces as it did.
    #[test]
    fn a_creature_forbidden_to_turn_fails_its_turn_with_minus_eight() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        s.w.get_mut(c).unwrap().effects.push(EffectData {
            flags: FLAG_TURN_DISABLED,
            ..EffectData::default()
        });
        let way = way(QUARTER);
        let before = off(&s, c, way);
        turn(&mut s, c, QUARTER);
        s.frames(2);
        assert_eq!(s.completes(c), [(TURN, TURN_DISABLED)]);
        assert_eq!(off(&s, c, way), before);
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

    /// A turn to an object that is gone (`TurnToObject` 0x007A69E0: `GetObjectById` null, the -1 at 0x007A6A44), as an
    /// interaction's turn to a partner destroyed after its walk: the command fails with -1.
    #[test]
    fn a_turn_to_an_object_gone_fails_its_command_with_minus_one() {
        /// An object id no object has.
        const GONE: u32 = 9_999;
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        turn(&mut s, c, QUARTER);
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), TURN, "turning");
        let front = &mut s.w.get_mut(c).unwrap().sub_actions.entries_mut()[0];
        front.action = crate::game::carry_out::SubAction::Turn(crate::game::carry_out::Turning::new(
            crate::game::carry_out::Toward::Object(GONE),
        ));
        s.frame(FRAME_MS);
        assert_eq!(s.completes(c), [(TURN, crate::game::combat::attack::FAILED)]);
    }
}
