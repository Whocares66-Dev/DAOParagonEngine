//! A creature turns where it stands to face a way.
//!
//! This is the whole of the turn command (a script's CommandTurn) and the step after a walk in other commands: a move
//! to a place with a facing, a talk's walk to the spot before its listener, an interaction's walk to its spot or its
//! partner. The creature does not snap round. Its movement controller turns it at its own rate, and the step waits
//! until the creature is within a degree of the way.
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
//! `Commands::TurnStart` 0x00742200, which adds 42 with the command's way; `Commands::TurnEnd` 0x00746E10, the
//! command's end, which is `MovementController::turn_end`.

use crate::game::carry_out;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::turn_toward::TURN_DISABLED;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::combat::attack::turn_toward::{turn_to_object_way, turn_to_point_way};
use crate::game::commands::CommandData;
use crate::game::commands::Subaction;
use crate::game::commands::{SUBACTION_TURN_OBJECT, SUBACTION_TURN_POINT};
use crate::game::data_arrays::Object;
use crate::math::Vec3;
use crate::world::objects::scene;

/// Sub-action 42's type, the turn to a facing (`TurnStart` 0x00742200; a move to a location's last step too).
pub(crate) const SUBACTION_TURN_FACING: u32 = 42;

/// What a turn turns toward, by its sub-action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Toward {
    /// Sub-action 42: a way, its vector 0 (`Turn` 0x007A6BA0: `TurnToward(owner, data, vector 0, -1, 1)` at
    /// 0x007A6BF4).
    Facing(Vec3),
    /// Sub-action 40: a point, its vector 0, the way to it from where the creature stands taken at each run
    /// ([`turn_to_point_way`]).
    Point(Vec3),
    /// Sub-action 39: an object, its object 0, the way to its turn goal taken at each run
    /// ([`turn_goal`](crate::game::combat::attack::turn_toward::turn_goal), [`turn_to_object_way`]).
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
            Toward::Facing(v) | Toward::Point(v) => record.data.set_vectors(vec![v]),
            Toward::Object(o) => record.data.set_objects(vec![o]),
        }
        record.data.set_flags(vec![i32::from(self.begun)]);
    }

    /// The turn a save's record of `kind` holds; none for a type that is no turn.
    pub(in crate::game::carry_out) fn read(kind: u32, record: &Subaction) -> Option<Self> {
        let vector = record.data.vectors().first().copied().unwrap_or_default();
        let toward = match kind {
            SUBACTION_TURN_FACING => Toward::Facing(vector),
            SUBACTION_TURN_POINT => Toward::Point(vector),
            SUBACTION_TURN_OBJECT => Toward::Object(record.data.get(Object::at(0))),
            _ => return None,
        };
        Some(Self {
            toward,
            begun: record.data.is_flag_set(0),
        })
    }
}

/// The turn command's start (`Commands::TurnStart` 0x00742200): the turn toward the command's way (sub-action 42,
/// 0x00742259), byte 0. CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is
/// the engine's.
pub(in crate::game::carry_out) fn turn_start(command: &CommandData) -> Vec<Entry> {
    let way = carry_out::turn_to(command);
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
        Toward::Object(target) => match crate::game::combat::attack::turn_toward::turn_goal(cx.game, object, target) {
            Some(goal) => turn_to_object_way(goal, here),
            None => return Answer::Failed(FAILED),
        },
    };
    let turn = if turning.begun { Turn::UnderWay } else { Turn::Starting };
    // TurnToObject hands TurnToward its object (0x007A6A9F), TurnToPoint and the facing's turn -1.
    let target = match turning.toward {
        Toward::Object(target) => Some(target),
        Toward::Facing(_) | Toward::Point(_) => None,
    };
    match turn_toward(cx, host, way, turn, target) {
        TurnRun::Disabled => Answer::Failed(TURN_DISABLED),
        TurnRun::Done => Answer::Done,
        TurnRun::Turning => {
            turning.begun = true;
            host.controller_mut().running = false;
            Answer::GoingOn
        }
    }
}

/// How far a turn has come when a run of it begins: the sub-action's flag 0, which the first run that finds the angle
/// over a degree sets (0x007A52DD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    /// No run has asked the movement controller for the way yet.
    Starting,
    /// The movement controller holds the way (`MovementController::turning`) and is turning to it.
    UnderWay,
}

/// One run of a turn toward `way` (`CSSubActionHandler::TurnToward` 0x007A51F0) on the creature's movement controller.
///
/// A turn starting that finds the creature within a degree of the way is done before anything is asked of the
/// controller (0x007A52D3). Over a degree with the effects' bit 2 the answer is the failure -8, the controller left as
/// it was (0x007A5301). Else the controller is given the way (`SetDesiredFacing` 0x00A638B0 at 0x007A5336) and the
/// turn's object as its move target (`SetMoveTarget` 0x007A3400 at 0x007A5345; none for a turn to a point or a facing,
/// whose -1 changes nothing) and, for a creature not drawn, stepped once in this run (0x007A534A to 0x007A53E2). A turn
/// under way that is now within a degree gets that step too, then its move target and its way are let go
/// (`ClearMoveTarget` at 0x007A53FC, `RequestStop` at 0x007A5403) and it is done.
fn turn_toward<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    way: Vec3,
    turn: Turn,
    target: Option<u32>,
) -> TurnRun {
    let object = cx.object;
    let facing = host.parts().1.orientation.to_angle();
    let run =
        crate::game::combat::attack::turn_toward::turn_toward_run(cx.game.world, cx.game.tables, object, way, facing);
    let drawn = scene::controller_drawn(cx.game.world, object);
    let ms = cx.update_ms as i32;
    let w = host.controller_mut();
    match (run, turn) {
        (TurnRun::Disabled, _) | (TurnRun::Done, Turn::Starting) => {}
        (TurnRun::Done, Turn::UnderWay) => {
            if target.is_some() {
                w.take_move_target(target);
            }
            w.turn_toward_update(drawn, way, ms);
            w.clear_move_target();
            w.turning = None;
        }
        (TurnRun::Turning, _) => {
            w.turning = Some(way);
            if target.is_some() {
                w.take_move_target(target);
            }
            w.turn_toward_update(drawn, way, ms);
        }
    }
    run
}
