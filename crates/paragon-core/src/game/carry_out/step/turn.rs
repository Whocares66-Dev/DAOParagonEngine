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
use crate::world::state::object::place::Place;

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
/// to an object gone, or of an owner that is dead (or no live creature for 39 and 40), fails with -1 (`TurnToObject`
/// 0x007A69E0, `TurnToPoint` 0x007A6AF0, `Turn` 0x007A6BA0).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, turning: &mut Turning) -> Answer {
    let object = cx.object;
    let here = host.here();
    let way = match turning.toward {
        Toward::Facing(way) => {
            if cx.game.world.is_dead(object) {
                return Answer::Failed(FAILED);
            }
            way
        }
        Toward::Point(point) => {
            if cx.game.world.creature(object).is_none() || cx.game.world.creature_dead(object) {
                return Answer::Failed(FAILED);
            }
            turn_to_point_way(point, here)
        }
        Toward::Object(target) => match crate::game::combat::attack::turn_toward::turn_goal(cx.game, object, target) {
            Some(goal) => turn_to_object_way(goal, here),
            None => return Answer::Failed(FAILED),
        },
    };
    // TurnToObject hands TurnToward its object (0x007A6A9F), TurnToPoint and the facing's turn -1.
    let target = match turning.toward {
        Toward::Object(target) => Some(target),
        Toward::Facing(_) | Toward::Point(_) => None,
    };
    let facing = host.parts().1.orientation.to_angle();
    let combat_speed = host.combat_speed(cx.game.world);
    let ms = cx.update_ms as i32;
    let mut turned_orientation = None;
    let result = crate::game::combat::attack::turn_toward::turn_toward(
        cx.game.world,
        cx.game.tables,
        object,
        way,
        facing,
        &mut turning.begun,
        |drawn, done| {
            let w = host.controller_mut();
            // `SetMoveTarget` (the call at 0x007A5345, which the exe makes after the ask; the ask reads no move target,
            // so the order between the two changes nothing).
            if target.is_some() {
                w.take_move_target(target);
            }
            turned_orientation = w.turn_toward_step(&*cx.game, object, way, drawn, ms, combat_speed);
            if done {
                w.turn_toward_done();
            }
        },
    );
    if let Some(orientation) = turned_orientation
        && let Some(o) = cx.game.world.place_mut(object)
    {
        o.orientation = orientation;
    }
    match result {
        TurnRun::Disabled => Answer::Failed(TURN_DISABLED),
        TurnRun::Done => Answer::Done,
        TurnRun::Turning => Answer::GoingOn,
    }
}

/// One run of a turn step for an object with no creature body (`Turn` 0x007A6BA0 and `TurnToward` 0x007A51F0's
/// non-creature branch): sub-actions 39 and 40 require a creature and fail with -1; sub-action 42 checks
/// `ForScript_IsDead`, calls `SetFacingAngle` (`CCPlaceable::SetFacingAngle` 0x0074BB10 for placeables,
/// `CCObject::SetFacingAngle` 0x00699EB0 otherwise), and completes once within a degree.
pub(super) fn run_object(game: &mut crate::game::Game<'_>, object: u32, turning: &mut Turning) -> Answer {
    let Toward::Facing(way) = turning.toward else {
        return Answer::Failed(FAILED);
    };
    if game.world.is_dead(object) {
        return Answer::Failed(FAILED);
    }
    let Some(facing) = game.world.place(object).map(Place::facing) else {
        return Answer::Failed(FAILED);
    };
    let mut set_angle = None;
    let result = crate::game::combat::attack::turn_toward::turn_toward(
        game.world,
        game.tables,
        object,
        way,
        facing,
        &mut turning.begun,
        |_, _| {
            set_angle = Some(Vec3::new(way.x, way.y, 0.0).normalized().to_angle());
        },
    );
    if let Some(angle) = set_angle {
        if game.world.placeable(object).is_some() {
            crate::world::objects::placeables::placeable_set_facing_angle(game.world, object, angle);
        } else if let Some(place) = game.world.place_mut(object) {
            place.set_facing(angle);
        }
    }
    match result {
        TurnRun::Disabled => Answer::Failed(TURN_DISABLED),
        TurnRun::Done => Answer::Done,
        TurnRun::Turning => Answer::GoingOn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::movement::Motion;
    use crate::game::carry_out::tests::Bare;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn step_turn(w: &mut World, host: &mut Bare, object: u32, turning: &mut Turning, ms: f32) -> Answer {
        let mut f = crate::scripting::delivery::functions(w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object,
            now: 0.0,
            frame_ms: ms,
            update_ms: ms,
        };
        run(&mut cx, host, turning)
    }

    /// An undrawn creature left in `Motion::Stopping` (after a banded walk) must finish its `Turn` cleanly instead
    /// of deadlocking, write its new orientation to the world, clear its move target, and stop the controller.
    #[test]
    fn undrawn_turn_exits_stopping_and_stops_on_completion() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            false,
            0.0,
        );
        crate::world::objects::scene::set_visibility_immediate(&mut w, c, false);

        let mut host = Bare::default();
        host.controller.orientation = Vec3::Y;
        host.controller.set_state(Motion::Stopping);
        host.controller.take_move_target(Some(c));

        let mut turning = Turning::facing(Vec3::X);
        let mut done = false;
        for _ in 0..40 {
            if step_turn(&mut w, &mut host, c, &mut turning, 50.0) == Answer::Done {
                done = true;
                break;
            }
        }
        assert!(done, "undrawn turn from Motion::Stopping must complete");
        assert!(
            host.controller.orientation.angle_between_unit_degrees(Vec3::X) <= 1.0,
            "controller faced target: {:?}",
            host.controller.orientation
        );
        assert_eq!(w.place(c).unwrap().orientation, host.controller.orientation);
        assert_eq!(host.controller.move_target, None);
        assert_eq!(host.controller.motion, Motion::Idle);
        assert_eq!(host.controller.turning, None);
    }

    /// Dead creatures fail `Turn` (0x007A6BA0) and `TurnToPoint` (0x007A6AF0) with -1 instead of stalling.
    #[test]
    fn dead_creature_fails_turn_and_turn_to_point() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, true);
        let mut host = Bare::default();
        assert_eq!(
            step_turn(&mut w, &mut host, c, &mut Turning::facing(Vec3::X), 50.0),
            Answer::Failed(FAILED)
        );
        assert_eq!(
            step_turn(&mut w, &mut host, c, &mut Turning::new(Toward::Point(Vec3::X)), 50.0),
            Answer::Failed(FAILED)
        );
    }

    /// Non-creature `Turn` calls `SetFacingAngle` (`CCPlaceable::SetFacingAngle` for placeables, immediate
    /// `CCObject::SetFacingAngle` for other living objects) and rejects non-facing turns and dead owners.
    #[test]
    fn non_creature_turn_sets_facing_angle_and_completes() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        // Health 0 placeable is dead -> fails with -1.
        assert_eq!(
            run_object(
                &mut crate::scripting::delivery::functions(&mut w).game,
                p,
                &mut Turning::facing(Vec3::X)
            ),
            Answer::Failed(FAILED)
        );
        w.placeable_mut(p).unwrap().durability.health = 10;
        // TurnToPoint / TurnToObject fail with -1 on non-creatures.
        assert_eq!(
            run_object(
                &mut crate::scripting::delivery::functions(&mut w).game,
                p,
                &mut Turning::new(Toward::Point(Vec3::X))
            ),
            Answer::Failed(FAILED)
        );
        let mut turning = Turning::facing(Vec3::X);
        assert_eq!(
            run_object(&mut crate::scripting::delivery::functions(&mut w).game, p, &mut turning),
            Answer::GoingOn
        );
        assert!(w.placeable(p).unwrap().turning);
        assert!((w.placeable(p).unwrap().turn_target - (-90.0)).abs() < 1e-3);
        crate::world::objects::placeables::placeable_update_turn(&mut w, &crate::game::NoTables, p, 0.1);
        assert_eq!(
            run_object(&mut crate::scripting::delivery::functions(&mut w).game, p, &mut turning),
            Answer::Done
        );

        // A waypoint (non-placeable living object: GetHealth() == 1) takes facing immediately and completes next step.
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let mut wp_turn = Turning::facing(Vec3::X);
        assert_eq!(
            run_object(
                &mut crate::scripting::delivery::functions(&mut w).game,
                wp,
                &mut wp_turn
            ),
            Answer::GoingOn
        );
        assert!((w.place(wp).unwrap().facing() - (-90.0)).abs() < 1e-3);
        assert_eq!(
            run_object(
                &mut crate::scripting::delivery::functions(&mut w).game,
                wp,
                &mut wp_turn
            ),
            Answer::Done
        );
    }
}
