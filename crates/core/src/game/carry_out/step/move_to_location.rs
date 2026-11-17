//! Sub-action 14, `CSSubActionHandler::MoveToLocation`, and the move update (0x007A9130) of a walk under way.

use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::in_way::Verdict;
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::game::approach;
use crate::game::approach::TIMEOUT;
use crate::game::carry_out::carrying::StartAt;
use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::grow_path;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::step::current_id;
use crate::game::carry_out::step::jump::jump;
use crate::game::carry_out::step::move_to_points::end_points;
use crate::game::carry_out::step::move_to_points::walk_points;
use crate::game::carry_out::step::talk::begin_talk;
use crate::game::carry_out::step::turn::Turn;
use crate::game::carry_out::step::turn::turn_toward;
use crate::game::carry_out::step::use_object::use_placeable;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::commands::CommandData;
use crate::game::commands::JUMP_TO_LOCATION;
use crate::game::commands::JUMP_TO_OBJECT;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::SUCCESSFUL;
use crate::math::Vec3;
use crate::scripting::commands::Functions;

/// The speed (m/s) under which a walk whose path is walked counts as stopped: its command ends once the controller has come
/// to rest from its stop, not while it still slides.
const STOPPED_SPEED: f32 = 0.01;

/// script.ldf's `COMMAND_FAILED_INVALID_PATH`: the move update's standing count fails the walk with it (0x007A9812-0x007A9830,
/// [`crate::game::combat::melee_ring::Stall`]).
const INVALID_PATH: i32 = -4;

/// A move's end with a failure: the walk dropped with no stop clip (the move's end, `MoveToLocationEnd` 0x00746D60), the
/// command completed with `status`, the pause played.
pub(super) fn fail_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, line: &str) {
    let (object, now) = (cx.object, cx.now);
    host.parts().1.drop_walk();
    cx.f.world.complete(object, status);
    host.play_pause();
    host.say(format!("{now:.2} s: object {object} {line}"));
}

/// The move update's answer 0 (going on) is -8 where hold position blocks the creature (FilterMoveResult 0x007A3190 at
/// 0x007A9190, 0x007A96B5 and 0x007A9894; [`crate::game::commands::queue::filter_move_result`]): the move ends as a stall's does.
fn hold_fails<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    if crate::game::commands::queue::filter_move_result(cx.f.world, cx.ctx.data, cx.object, 0)
        != crate::game::combat::ability::DISABLED
    {
        return;
    }
    let c = host.parts().0;
    c.approach_timer = None;
    c.moving = false;
    c.goal = None;
    c.band = None;
    c.using = None;
    c.talking = None;
    fail_walk(cx, host, crate::game::combat::ability::DISABLED, "is held in position");
}

/// #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's on a move under way): the same
/// command, its way found again from where it is, run or walked as it now says; none found, it fails as a move with no way
/// does. A walker waiting for a creature in its way takes no new goal until the wait is out: the move update answers 0 at its
/// head in state 4, flag 3 or not (0x007A9190). Whether it was.
pub(super) fn retarget<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
    let object = cx.object;
    let c = host.parts().0;
    if !c.moving || matches!(c.blocked, Blocked::Waiting(_)) || c.goal.is_none() {
        return false;
    }
    let Some((id, to)) =
        cx.f.world
            .get_mut(object)
            .and_then(|o| o.current.as_mut())
            .and_then(|c| {
                let to = c
                    .location
                    .filter(|_| c.kind == MOVE_TO_LOCATION && c.flag(crate::game::commands::FLAG_REGOAL))?
                    .position;
                // The request clears flag 3 (0x007A9307).
                c.set_flag(crate::game::commands::FLAG_REGOAL, false);
                Some((c.id, to))
            })
    else {
        return false;
    };
    let c = host.parts().0;
    c.goal = Some(to);
    c.approach_timer = None;
    // Run or walk is decided again on the new path (the search's Move, #277).
    // The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226, "What the move
    // does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed, the movement state
    // not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0; 0x00A62890 puts a new empty path
    // object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new search, call 1 in this update. Its straight
    // walk (Direct, before the driver) answers 1 at once, so a re-follow over open ground walks on now; a search whose answer is
    // not due (the setup's 4, DAOLib dev/PATHFINDING.md "Every walk's search, its answers and a retarget") holds it 1 or 2
    // updates ([`step_search`]). Meanwhile the walker goes on to the waypoint it was walking to, its movement state kept
    // (`HoldAtWaypoint` 0x00A62BC0 before the free, `FinishDirectPath` 0x00A62C30 on the fresh call's 4).
    c.searching = Some(Searching {
        command: id,
        goal: to,
        range: (0.0, 0.0),
        calls: 0,
        then: Then::Move {
            location: true,
            retarget: true,
            asked: to,
        },
    });
    step_search(cx, host);
    true
}

/// A move under way (the move update 0x007A9130 for its sub-action): its timeout, the creature in its way, the re-path, the
/// path still growing, the walk through places, the band or the path's end, the standing count, the turn after; done when
/// its path is walked and the creature has stopped. Whether the step ends here.
pub(super) fn walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) -> bool {
    let (object, now) = (cx.object, cx.now);
    let c = host.parts().0;
    if c.approach_timer.as_mut().is_some_and(|a| a.timed_out()) {
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        fail_walk(cx, host, TIMEOUT, "times out");
        return true;
    }
    // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
    // `crate::ai::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head (0x007A9190): nothing walks,
    // no standing is counted, no arrival. A walk through places runs its own move update ([`walk_points`]), the waiting and
    // the re-path in it: its sub-action goes on past them (0x007A9BD0 searches ahead while the update answers 0).
    let (points, blocked) = (c.points.is_some(), c.blocked);
    if !points && matches!(blocked, Blocked::Waiting(_)) {
        hold_fails(cx, host);
        return true;
    }
    // State 2: its way searched afresh to the same goal (0x007A9190 forces flag 3; 0x007A9240), the standing count kept
    // (0x007A9250 resets it only for another state).
    if !points && blocked == Blocked::Repath {
        let (c, w) = host.parts();
        let goal = c.held.take().or_else(|| w.path.last().copied());
        if let Some(goal) = goal
            && let Some(command) = current_id(cx.f.world, object)
        {
            host.say(format!("{now:.2} s: object {object} searches its way again"));
            host.parts().0.searching = Some(Searching {
                command,
                goal,
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Repath,
            });
            step_search(cx, host);
            return true;
        }
    }
    // A path the search is still making longer takes this update's call of RequestPath (flag 4, the move update's search
    // block after its waiting and re-path tests and before its walk part, 0x007A9240-0x007A93D5); a 4 or a failure returns
    // before the walk part.
    if !points && host.parts().0.growing.is_some() && grow_path(cx, host) {
        return true;
    }
    let was = standing_at(cx, host);
    take_move_target(cx, host, was);
    step_undrawn(cx, host, update_ms);
    let here = standing_at(cx, host);
    let met_controlled = in_the_way(cx, host, here);
    // The move update's walk part then keeps the walker out of a conversation's space (`KeepWalkerOutOfConversation` 0x007A3B90,
    // called at 0x007A961A after the in-the-way reaction): in the dialogue mode only, a walker outside the box whose point two
    // personal spaces ahead (`CCCreature::PersonalSpace` 0x006A21A0, slot 0x9C) is inside it is held, state 4 with a timer of
    // 0x7FFFFFFF, and listed for the mode's leave.
    let w = host.parts().1;
    if cx.f.world.game_mode_controller.mode() == crate::gui::GameMode::Dialog && w.path.get(w.next).is_some() {
        let appearance = cx.f.world.get(object).map_or(0, |o| o.appearance);
        let space = crate::game::combat::attack::reach::per_space_of(cx.ctx.data, appearance);
        let forward = host.forward();
        let c = host.parts().0;
        if cx.f.world.keep_out.keep_walker_out_of_conversation(
            true,
            Some(c.blocked.state()),
            object,
            here.xy(),
            forward.xy(),
            space,
        ) {
            c.blocked.keep();
        }
    }
    // A walk through places: its run (0x007A9BD0) after the in-the-way pass, its move update's band and standing count its own;
    // ended by its answer. The sub-action runs in its creature's update, which the world's time slice paces (`ai_slice`,
    // World_Update 0x0064B010): it runs at the creature's turn, its search included.
    if host.parts().0.points.is_some()
        && let Some(answer) = walk_points(cx, host, met_controlled)
    {
        if answer != 0 {
            end_points(cx, host, answer);
            host.say(format!(
                "{now:.2} s: object {object} ends its walk through places: {answer}"
            ));
        }
        return true;
    }
    // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update each
    // frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1, 0x007A9770):
    // not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before the update on the
    // later runs of ApproachMelee ([`use_walk`]). A walk with no band (a turn) ends with its path, as before.
    let (c, w) = host.parts();
    let in_band = c.band.is_some_and(|b| b.holds(here.xy()));
    if in_band {
        w.stop_movement(true);
    }
    if !in_band && !met_controlled && !stands(cx, host, update_ms) {
        return true;
    }
    arrive(cx, host)
}

/// The least a step must move the creature, squared metres, for the world to take its direction as the creature's
/// move direction: under it the direction of the last step that moved is kept.
const MOVED_SQUARED: f32 = 1e-10;

/// The move update's own step of a creature that is not drawn (0x007A9130, 0x007A94EC to 0x007A9521): its movement
/// controller is updated here, on the creature's own timer step (the frame's +0x30 from `ObjectTimer` +8, 0x007A9499),
/// and the creature is put where the controller says (`CCObject::SetPosition` with no capsule step, 0x007A9516, which
/// snaps a move over 0.05 m to the ground) and faced as the controller faces (`CCObject::SetOrientation` 0x00694CE0,
/// the call at 0x007A9521). A creature that is drawn is stepped by its own update in the client pass, not here. What the snap's
/// search reads of a mover (`World::moving`, `World::move_direction`) is kept as the walk system keeps it for a
/// creature drawn.
fn step_undrawn<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) {
    let object = cx.object;
    if crate::world::objects::scene::controller_drawn(cx.f.world, object) || !cx.f.world.movement_enabled(object) {
        return;
    }
    let Some(was) = cx.f.world.get(object).map(|o| o.position) else {
        return;
    };
    let in_combat = approach::is_in_combat(cx.f.world, object);
    let pace = crate::ai::movement::get_speed(cx.f.world, object, host.table_speed(in_combat));
    let (moved, moving, facing) = {
        let f = &*cx.f;
        let w = host.parts().1;
        let target = w.move_target;
        let aim = |from: Vec3| {
            target.map(|t| crate::ai::strafe::direction_to_target(from, crate::ai::strafe::aim_point(f, t, from)))
        };
        let mut frame = UndrawnFrame {
            ms: update_ms as i32,
            position: was,
            pace,
            in_combat,
            aim: &aim,
        };
        let updated = w.update_undrawn(&mut frame);
        (
            updated.then_some(frame.position),
            w.is_moving(true, false),
            w.orientation,
        )
    };
    let world = &mut *cx.f.world;
    if moving {
        world.moving.insert(object);
    } else {
        world.moving.remove(&object);
        world.move_direction.remove(&object);
    }
    if let Some(to) = moved {
        let stepped = (to - was).xy();
        if stepped.length_squared() > MOVED_SQUARED {
            world.move_direction.insert(object, stepped);
        }
        cx.f.set_position(object, to, false);
    }
    if let Some(o) = cx.f.world.get_mut(object) {
        o.orientation = facing;
    }
}

/// The walk part's move target, before the controller's frame is made (0x007A93F6 to 0x007A9488, ahead of the frame at
/// 0x007A9494): the attack target where it is within the approach range of the move's goal (`IsWithinCombatApproachRange`
/// with the goal, the facing not checked, then `SetMoveTarget` 0x007A3400 at 0x007A9430), else none (`ClearMoveTarget`
/// 0x00742D30); a creature with the strafe clips only. A walk whose data has flag 2 set (a use's) is not asked and clears it
/// (`JNZ 0x007a9482`). So the step a creature not drawn takes in this run already faces the target it took.
fn take_move_target<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, here: Vec3) {
    let object = cx.object;
    let no_move_target =
        cx.f.world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(crate::ai::strafe::walk_takes_no_move_target);
    let strafes = host.strafes();
    let w = host.parts().1;
    if no_move_target {
        w.clear_move_target();
    } else if strafes {
        let mut f = Functions::new(cx.f.world);
        f.data = cx.ctx.data;
        let goal = w.path.last().copied().unwrap_or(here);
        let target = crate::ai::strafe::within_approach_range(&f, object, goal, false, w.move_target.is_some());
        w.take_move_target(target);
    }
}

/// Where the creature is for the move update: a creature drawn where its body is drawn; one not drawn where the world
/// has it, its own step having put it there ([`step_undrawn`]).
fn standing_at<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>) -> Vec3 {
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, cx.object);
    let placed = cx.f.world.get(cx.object).map(|o| o.position);
    placed.filter(|_| !drawn).unwrap_or_else(|| host.here())
}

/// The walk part's look at who is in its way (0x007A95DF: out of combat 0x007A3810, then 0x007A3A20 on 1; in combat
/// 0x007A8FF0), from the walker's place toward its next waypoint. A follow move (flag 12) the controlled creature blocks is
/// stopped and done (0x006A9430(1), the move update's 1): its path dropped, it ends as an arrival does, once stopped. Whether
/// it met the controlled creature.
fn in_the_way<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, here: Vec3) -> bool {
    let (object, now) = (cx.object, cx.now);
    let w = host.parts().1;
    let Some(next) = w.path.get(w.next).copied() else {
        return false;
    };
    let current = cx.f.world.get(object).and_then(|o| o.current.as_ref());
    let follow = current.is_some_and(|c| c.flag(in_way::FLAG_FOLLOW));
    let in_combat = approach::is_in_combat(cx.f.world, object);
    let mut blocked = host.parts().0.blocked;
    let mut f = Functions::new(cx.f.world);
    f.data = cx.ctx.data;
    let verdict = in_way::step(
        &mut f,
        object,
        here,
        next - here,
        follow,
        in_combat,
        &mut blocked,
        &|w, o| approach::is_in_combat(w, o),
        // The rooms' visibility (the candidates' room mask, as perception's; every room without a ground).
        &|w, a, b| host.views(w, a, b),
    );
    let (c, w) = host.parts();
    c.blocked = blocked;
    let met = verdict == Verdict::Done;
    if met {
        w.stop_movement(true);
        c.band = None;
    }
    match verdict {
        Verdict::Done => host.say(format!("{now:.2} s: object {object} met the controlled creature")),
        Verdict::Blocked => host.say(format!("{now:.2} s: object {object} blocked: {blocked:?}")),
        _ => {}
    }
    met
}

/// A walk not in its band: standing too long fails it; a turn in flight is run; a walk still going holds (the hold position's
/// -8). Whether the walk has ended its moving and goes on to its arrival.
fn stands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) -> bool {
    let (object, now) = (cx.object, cx.now);
    let here = standing_at(cx, host);
    // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in the move
    // update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under 300 ms (2 s out of
    // combat) (DAOLib dev/TURN_BASED.md, [`crate::game::combat::melee_ring::Stall`]); a use's walk is ApproachMelee's, the same update. A move to an
    // object's update counts the same way: the command adds sub-action 4 for a placeable or 15 for another object
    // (`MoveToObjectStart` 0x00746F00), and the approaches that run them (`ApproachMelee` 0x007AA560 at 0x007AA7CC,
    // `ApproachRanged` 0x007AA200 at 0x007AA546) and a move to several places (sub-action 52, 0x007A9BD0) call 0x007A9130 with
    // the parameter 7, as `MoveToLocation` does (0x007A9BB9).
    let quick = approach::quick_stall(cx.f.world, object);
    let level = crate::ai::ai_level::ai_level(cx.f.world, object);
    let (c, w) = host.parts();
    if (c.band.is_some() || w.next < w.path.len()) && c.stall.stood(here.xy(), update_ms, quick, level) {
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        // Slot 33's arrival is tested each update, so a use held short of its spot (the Fade's jump portals) has arrived
        // before this.
        c.band = None;
        c.using = None;
        c.talking = None;
        fail_walk(cx, host, INVALID_PATH, "stood too long");
        return false;
    }
    // A turn under way (sub-actions 39, 40 and 42) is run again each step once the walk before it is over; a creature
    // forbidden to turn meanwhile fails its command (-8).
    let walked = w.next >= w.path.len() && c.band.is_none();
    match w.turning {
        Some(way) if walked => {
            if turn_toward(cx, host, way, Turn::UnderWay) == TurnRun::Disabled {
                let (c, w) = host.parts();
                c.moving = false;
                c.talking = None;
                w.drop_walk();
                cx.f.world
                    .complete(object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
                host.say(format!("{now:.2} s: object {object}'s turn is disabled"));
                return false;
            }
        }
        // A way asked of a creature still walking: a controller not drawn is stepped toward it in the step all the same.
        Some(way) => {
            let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
            w.turn_toward_update(drawn, way, update_ms as i32);
        }
        None => {}
    }
    let (c, w) = host.parts();
    if c.band.is_some() || w.next < w.path.len() || w.speed > STOPPED_SPEED || w.turning.is_some() {
        hold_fails(cx, host);
        return false;
    }
    true
}

/// A walk ended in its band or at its path's end: a use's sub-action 21, a talk's turn and speech, a move to a location's
/// turn to its orientation, then the command done (an interaction's walk going on to its next step). Whether the step ends
/// here.
pub(super) fn arrive<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
    let (object, now) = (cx.object, cx.now);
    let c = host.parts().0;
    c.approach_timer = None;
    c.moving = false;
    c.goal = None;
    c.band = None;
    // A use's walk ended: ApproachMelee (0x007AA560) is done only on arrival (the spot within 0.05 m, or slot 33's test,
    // 0x0074D0A0: within 1.0 of the placeable's centre, or no farther from it than the spot is); a walk that stops short (a
    // path to the nearest point of an unreachable place: the answer 1 with a path that stops short, DAOLib dev/PATHFINDING.md
    // section 8) leaves the user standing, and the move update's stuck counter ends the command with -4, INVALID_PATH
    // (dev/PLACEABLES.md (c); dev/TURN_BASED.md "When the approach would not arrive"), with no use sent.
    let status = SUCCESSFUL;
    if let Some(using) = c.using.take()
        && using.uses
    {
        // Arrived: the band holds or slot 33 answered; the path's end outside both is the stall's -4. A move to the placeable
        // ends here; a use's sub-action 21 follows.
        use_placeable(cx, host, using.target);
    }
    let c = host.parts().0;
    if let Some(target) = c.talking.take() {
        match c.talk_face.take() {
            // Sub-action 40 after the walk to the spot (0x007452A0): TurnToPoint (0x007A6AF0) turns toward the target's place,
            // `TurnToward` (0x007A51F0) on the normalised way to it ([`crate::game::combat::attack::turn_toward::turn_to_point_way`]), and the talk follows the turn.
            Some(point) => {
                let way = crate::game::combat::attack::turn_toward::turn_to_point_way(point, host.here());
                match turn_toward(cx, host, way, Turn::Starting) {
                    TurnRun::Disabled => {
                        cx.f.world
                            .complete(object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
                        return true;
                    }
                    // Faced already: the talk follows at once, as with no turn.
                    TurnRun::Done => begin_talk(cx.f.world, host.parts().0, target, object),
                    TurnRun::Turning => {
                        let (c, w) = host.parts();
                        c.talking = Some(target);
                        c.moving = true;
                        w.running = false;
                        return true;
                    }
                }
            }
            None => begin_talk(cx.f.world, c, target, object),
        }
    }
    // MoveToLocation is 36, 14, then 42 (0x00745630): the move done, the creature turns to the location's orientation
    // (TurnToward 0x007A51F0, done within 1 degree) and the command ends after the turn, not with the move. A walk with no
    // band (the turn itself) ends as before; a zero orientation, a click's or a follow's, turns not at all.
    let c = host.parts().0;
    let interacting = c.interact.is_some();
    if !c.turned
        && !interacting
        && let Some(location) =
            cx.f.world
                .get(object)
                .and_then(|o| o.current.as_ref())
                .filter(|c| c.kind == MOVE_TO_LOCATION)
                .and_then(|c| c.location)
                .and_then(|l| l.turn())
    {
        c.turned = true;
        // Sub-action 42's first run: -8 over a degree for a creature forbidden to turn.
        match turn_toward(cx, host, location, Turn::Starting) {
            TurnRun::Disabled => {
                cx.f.world
                    .complete(object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
                return true;
            }
            // Faced already: the turn answers 1 on its first run (0x007A52D3), in the step the walk ended in (the runner
            // goes on to the next sub-action with the time the walk left, 0x0073CB60): the command ends with the walk, below.
            TurnRun::Done => {}
            TurnRun::Turning => {
                let (c, w) = host.parts();
                c.moving = true;
                w.running = false;
                return true;
            }
        }
    }
    // An interaction's walk or turn done goes on to its next step ([`interaction`]), the command not ended.
    if !interacting {
        cx.f.world.complete(object, status);
    }
    announce(host, format!("{now:.2} s: object {object} arrives"));
    // A walk stops dead, the pause fading in (the anim controller's stop with no clip goes to its idle, `EndTransition`
    // 0x00A6BF70); a run's stop clip hands back to the pause itself.
    if host.parts().1.held.is_none() {
        host.enter_idle();
    }
    // Its command goes on, not to begin again: [`interaction`] takes it from here at the next step.
    interacting
}

/// Moves and jumps: to a location's place, or to an object's. A group move's member sets off after its delay (#34,
/// [`crate::game::carry_out::move_start_at`]); else sub-action 14's first run ([`set_off`], `CSSubActionHandler::MoveToLocation` 0x007A99B0):
/// a creature already in the band of floats 0 and 1 about the place has arrived, else the first call of the move's search,
/// in the start's own update (the first run goes on to the move update, 0x007A9BB9): an answer due on a later call is
/// answer 4 now, asked again on the next update.
pub(super) fn begin_move<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let target = match command.kind {
        MOVE_TO_LOCATION | JUMP_TO_LOCATION => command.location.map(|l| l.position),
        _ => command
            .objects
            .first()
            .and_then(|o| cx.f.world.get(*o))
            .map(|o| o.position),
    };
    let Some(target) = target else {
        host.log(&format!(
            "{now:.2} s: object {object} has no target to move to ({:?})",
            command.objects
        ));
        // CommandMoveToObject's start (0x00746F00) with an id that names no object adds no sub-action, and a command with none
        // ends in success (DAOLib dev/script_commands/commands.md); the others fail.
        cx.f.world
            .complete(object, crate::game::carry_out::no_target_status(command.kind));
        return;
    };
    if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
        jump(cx, host, command, target);
        return;
    }
    // Sub-action 14's int 2 is the start's (`GetMovementMode` 0x00745250, CALL at 0x007456FB), asked before the delay.
    let mode = crate::ai::drive::creature_movement_mode(cx.f.world, object);
    if let Some(due) = crate::game::carry_out::move_start_at(command, now) {
        host.parts().0.start_at = Some(StartAt { due, mode });
        return;
    }
    set_off(cx, host, command, target, mode);
}

/// A move to a location's sub-action 14 from its first run ([`move_to_location`]) on the command's `place` and floats 0 and
/// 1, `mode` its int 2: arrived, the move's turn (sub-action 42) follows as after a walk ([`arrive`]); else the first call of
/// the move's search, in this update.
pub(super) fn set_off<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    place: Vec3,
    mode: i32,
) {
    let floats = (
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let Some((goal, range)) = move_to_location(cx, host, place, floats, mode) else {
        arrive(cx, host);
        return;
    };
    host.parts().0.searching = Some(Searching {
        command: command.id,
        goal,
        range,
        calls: 0,
        then: Then::Move {
            location: command.kind == MOVE_TO_LOCATION,
            retarget: false,
            asked: goal,
        },
    });
    step_search(cx, host);
}

/// `CSSubActionHandler::MoveToLocation` (0x007A99B0), sub-action 14, its first run (flag 0 clear) up to the move update:
/// vector 0, `place`, is put on the ground (`CCArea::GroundHeight` 0x00685430 at 0x007A9A6C) and written to vectors 0 and
/// 1; floats 0 and 1 (`floats`) are clamped (`ClampRangeFloats` 0x007A2270 at 0x007A9A94). A creature already in their
/// band about the place (`WithinBand` 0x007A3090 at 0x007A9B53) answers 1 (0x007A9B66) with nothing else done: none.
/// Else the weapon state is set from int 2, `mode`, over the legs (`SetWeaponState(creature, int 2, 1)` at 0x007A9B7E) and
/// the place and the clamped floats are answered, for the search the caller starts: [`step_search`]'s first call switches
/// off the auto-cancel modes (0x007A9B96), chooses the goal (`SetApproachGoal` 0x007A6CA0 at 0x007A9BA4), sets float 2 to
/// float 0 less float 1 ([`Band::ranged`], 0x007A9AEC) and runs the move update (0x007A9BB9), as every later run does
/// alone (the JNZ at 0x007A9A10).
///
/// Left out: the -3 for a null creature, sub-action or data (0x007A99DA) and for a creature in no area (0x007A9A03), which
/// no start passes (each adds sub-action 14 for a creature it has, with data it made) and no command's step meets (it runs
/// for the creatures of the world's areas); flag 7's sight (`Combat::LineOfSightToPoint` at 0x007A9B1B), a flag none of the
/// data run here has (`CommandMoveToLocation` 0x0066F080 sets flags 1 and 10, `QueueMoveToLocation` 0x0069EF30 flags 1, 6,
/// 9 and 12, `Commands::StartConversationStart` 0x007452A0 flag 1); and vector 2, the standing count's last place
/// (0x007A9A3D), which the move update's search block places itself ([`step_search`]).
/// Not run through here: an interaction's walk to its spot and an ability's to a ground point, which start their own
/// searches ([`begin_interaction`], `crate::game::cast`).
pub(super) fn move_to_location<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    place: Vec3,
    floats: (f32, f32),
    mode: i32,
) -> Option<(Vec3, (f32, f32))> {
    let place = place
        .xy()
        .extend(cx.ctx.data.and_then(|d| d.ground_height(place)).unwrap_or(place.z));
    let (most, least) = approach::clamp_range(floats.0, floats.1);
    if crate::game::combat::melee_ring::within_band(host.here().xy(), place.xy(), most, least) {
        return None;
    }
    host.set_weapon_state(cx.f.world, cx.object, mode, cx.now);
    Some((place, (most, least)))
}

#[cfg(test)]
mod tests {
    use super::INVALID_PATH;
    use crate::ai::movement::Motion;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::{
        COMMAND_COMPLETE, CommandData, FLAG_DEACTIVATE, Location, MOVE_TO_LOCATION, SUCCESSFUL,
    };
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::events::EventData;
    use crate::world::state::object::ObjectType;

    /// Where the tests' walker starts and where it is sent, on [`open_ground`].
    const START: Vec3 = Vec3::new(5.0, 10.0, 0.0);
    const GOAL: Vec3 = Vec3::new(9.0, 10.0, 0.0);
    /// The walker's walking speed, metres a second.
    const WALK_SPEED: f32 = 2.0;
    /// How near its place a walk that arrived has put its creature, metres: the search may move the goal to the
    /// nearest free spot of the grid's half-metre cells.
    const ARRIVED_WITHIN: f32 = 0.5;
    /// How near the way it walked a creature faces at its walk's end, degrees.
    const FACED_WITHIN: f32 = 1.0;
    /// The most frames a test waits for a walk's end.
    const MOST_FRAMES: usize = 400;

    /// A walk grid of open ground, 20 m a side in half-metre cells.
    fn open_ground() -> WalkGrid {
        let side = 40;
        WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
    }

    /// A stage on open ground with a creature at [`START`] that walks at [`WALK_SPEED`].
    fn walker() -> (Stage, u32) {
        let mut s = Stage::new();
        s.ground = Some(open_ground());
        let c = s.creature(START);
        s.bodies.get_mut(&c).unwrap().controller.walk_speed = WALK_SPEED;
        (s, c)
    }

    /// A move to `to` queued on `c`, with no facing asked there: a zero orientation vector, as a click's move has,
    /// which the move's last turn takes as no way to turn to.
    fn move_to(s: &mut Stage, c: u32, to: Vec3) {
        let location = Location {
            area: s.area,
            position: to,
            facing: 0.0,
            orientation: Some(Vec3::ZERO),
        };
        s.w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                location: Some(location),
                ..CommandData::default()
            },
        );
    }

    /// Frames until `c` has no command under way, at most [`MOST_FRAMES`]: how many passed.
    fn until_over(s: &mut Stage, c: u32) -> usize {
        for frame in 1..=MOST_FRAMES {
            s.frame(FRAME_MS);
            if s.current(c) == 0 {
                return frame;
            }
        }
        panic!("the command never ended: {:?}", s.w.get(c).unwrap().position);
    }

    /// The COMMAND_COMPLETE events queued to `c`, taken off the queue.
    fn complete_events(s: &mut Stage, c: u32) -> Vec<EventData> {
        let mut events = s.queued();
        events.retain(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE);
        events.into_iter().map(|(_, e)| e).collect()
    }

    /// How far `c` is from `from` over the ground, metres.
    fn away(s: &Stage, c: u32, from: Vec3) -> f32 {
        s.w.get(c).unwrap().position.xy().distance(from.xy())
    }

    /// The move update's own step (0x007A9130, 0x007A94EC to 0x007A9521): a creature that is not drawn is carried
    /// along its path by its move's own runs, each updating its movement controller and placing the creature, so it
    /// arrives at its place and its command ends with success with no update of its body.
    #[test]
    fn a_creature_that_is_not_drawn_is_walked_to_its_place_by_its_moves_own_runs() {
        let (mut s, c) = walker();
        s.hide(c);
        move_to(&mut s, c, GOAL);
        for _ in 0..MOST_FRAMES {
            s.frame(FRAME_MS);
            if s.current(c) == 0 {
                break;
            }
        }
        let o = s.w.get(c).unwrap();
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{:?}", o.position);
        assert!(
            o.orientation.angle_between(GOAL - START) < FACED_WITHIN,
            "it faces the way it walked: {:?}",
            o.orientation
        );
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    }

    /// The step is taken only where the controller's drawn byte is clear (0x007A94EC): a creature that is drawn is
    /// moved by its own update in the client pass, which the stage's bare body has none of, so its move's runs leave
    /// it where it stands.
    #[test]
    fn a_creature_that_is_drawn_is_not_moved_by_its_moves_runs() {
        let (mut s, c) = walker();
        move_to(&mut s, c, GOAL);
        s.frames(20);
        assert_eq!(away(&s, c, START), 0.0);
        assert_eq!(s.current(c), MOVE_TO_LOCATION);
    }

    /// The move update takes its move target before it makes the controller's frame (`SetMoveTarget` at 0x007A9430,
    /// the frame at 0x007A9494): a creature not drawn, walking past a foe it is told to attack, turns toward the foe in
    /// the very step of the run that takes it as its target, where it would otherwise face its way for that step and turn
    /// a step late.
    #[test]
    fn a_walker_not_drawn_turns_toward_its_new_attack_target_in_the_run_that_takes_it() {
        // How far from east a facing still counts as east, and how far toward the foe one step's turn takes it at
        // least (the foe lies about 30 degrees off the way; the fast turn covers that in a few steps).
        const EAST_WITHIN: f32 = 0.05;
        const TURNED_BY: f32 = 0.1;
        let (mut s, c) = walker();
        s.hide(c);
        s.bodies.get_mut(&c).unwrap().strafes = true;
        // A living foe off the way (a gone or dead target is put back to none at the owner's turn, 0x007C3490).
        let foe = s.creature(START + Vec3::new(1.5, 0.8, 0.0));
        s.w.get_mut(c).unwrap().orientation = Vec3::X;
        move_to(&mut s, c, START + Vec3::new(2.0, 0.0, 0.0));
        // Fixture: under way along its straight path east, within reach of the foe.
        for _ in 0..MOST_FRAMES {
            if away(&s, c, START) > 0.6 {
                break;
            }
            s.frame(FRAME_MS);
        }
        let before = s.w.get(c).unwrap().orientation;
        assert!(before.y.abs() < EAST_WITHIN, "fixture: facing its way east: {before:?}");
        let o = s.w.get_mut(c).unwrap();
        o.creature.attack_target = Some(foe);
        o.state.insert("combat_state", 1);
        // Its move's next run: the next frame that moves it (a creature's runs come at its turn of the slice).
        let was = s.w.get(c).unwrap().position;
        for _ in 0..MOST_FRAMES {
            s.frame(FRAME_MS);
            if s.w.get(c).unwrap().position != was {
                break;
            }
        }
        let facing = s.w.get(c).unwrap().orientation;
        assert_eq!(
            s.bodies[&c].controller.move_target,
            Some(foe),
            "the foe is its move target"
        );
        assert!(
            facing.y > TURNED_BY,
            "it turned toward the foe in that step: {facing:?}"
        );
    }

    /// Commands' property 3 for a walk (`CCObject::StepCommands` 0x0073D320: a sub-action list run empty ends the
    /// command at the owner's next step): in the step whose run finds the walker in its band the move is still the
    /// command under way, the creature standing at its place; the step after ends it with success.
    #[test]
    fn a_walk_that_arrives_is_still_under_way_in_that_step_and_ends_with_success_at_the_next() {
        let (mut s, c) = walker();
        s.hide(c);
        move_to(&mut s, c, GOAL);
        for _ in 0..MOST_FRAMES {
            s.frame(FRAME_MS);
            if s.w.finished(c) {
                break;
            }
        }
        assert_eq!(s.current(c), MOVE_TO_LOCATION, "arrived, the command not yet ended");
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
        assert!(complete_events(&mut s, c).is_empty());
        s.frame(FRAME_MS);
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION));
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    }

    /// The move update's standing count (0x007A9130, 0x007A97DA to 0x007A9830): a walker above AI level 1 that
    /// moves under 2 cm an update for more than two seconds of updates, out of combat, fails its move with
    /// COMMAND_FAILED_INVALID_PATH, in the step that counted it; and a move that did not succeed has dropped its walk
    /// (`MoveToLocationEnd` 0x00746D60: the path gone, the controller idle).
    #[test]
    fn a_walker_that_stands_for_two_seconds_fails_with_invalid_path_and_drops_its_walk() {
        /// An AI level above 1, at which the count runs (0x007A97DA).
        const COUNTED_LEVEL: i32 = 3;
        /// The frames two seconds of standing take, and a few over for the walk's first runs.
        const TWO_SECONDS: usize = (2000.0 / FRAME_MS) as usize;
        let (mut s, c) = walker();
        s.hide(c);
        // A creature with no speed of its own: its controller steps it nowhere.
        s.bodies.get_mut(&c).unwrap().controller.walk_speed = 0.0;
        move_to(&mut s, c, GOAL);
        let mut frames = 0;
        while s.current(c) != 0 || frames == 0 {
            s.w.get_mut(c).unwrap().state.insert("ai_level", COUNTED_LEVEL);
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "the move never failed");
        }
        assert!(
            frames > TWO_SECONDS,
            "not before two seconds of standing: {frames} frames"
        );
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, INVALID_PATH)]);
        assert_eq!(away(&s, c, START), 0.0);
        let w = &s.bodies[&c].controller;
        assert!(w.path.is_empty());
        assert_eq!(w.motion, Motion::Idle);
    }

    /// Commands' property 9 for a move that succeeds (`MoveToLocationEnd` 0x00746D60 reads the deactivation-pending
    /// byte and deactivates the owner after the shared end): a move queued with its deactivate flag leaves its
    /// owner inactive once it has arrived and ended; the same move without the flag leaves it active.
    #[test]
    fn a_move_with_its_deactivate_flag_leaves_its_owner_inactive_once_it_has_arrived() {
        for (deactivate, active_after) in [(true, false), (false, true)] {
            let (mut s, c) = walker();
            s.hide(c);
            move_to(&mut s, c, GOAL);
            s.w.get_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, deactivate);
            until_over(&mut s, c);
            assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
            assert_eq!(s.w.get(c).unwrap().active, active_after, "deactivate {deactivate}");
            assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
        }
    }

    /// Data whose every placeable has a 20 m walk patch about it, so that the placeable on a door's cells covers the
    /// place a path was barred at (`CCCreature::PathBlocker` 0x006A7E10's cover test).
    struct Covering;

    impl crate::world::game::Data for Covering {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn walk_patch(&self, _: i32, _: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
            Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
                columns: 20,
                rows: 20,
                cell: 1.0,
                base: Vec2::new(-9.5, -9.5),
                padding: 0.0,
                cells: vec![0; 400],
            })
        }
    }

    static COVERING: Covering = Covering;

    /// Commands' property 5 for a barred path (the move update's answer 6, 0x007A92F8: the walker stopped, the
    /// sub-action failed with -9; `SendCommandComplete` 0x00743DD0 puts the creature's PathBlocker in object 2 for
    /// that status, 0x00743EE8): a walk whose way is walled off but for a shut door ends with
    /// COMMAND_FAILED_PATH_ACTION_REQUIRED, and its COMMAND_COMPLETE names the door.
    #[test]
    fn a_walk_barred_by_a_shut_door_fails_with_minus_nine_and_its_complete_event_names_the_door() {
        /// script.ldf's COMMAND_FAILED_PATH_ACTION_REQUIRED.
        const PATH_ACTION_REQUIRED: i32 = -9;
        /// The grid's cell kinds of a wall and of a shut door (`ai/pathfinding/grid.rs`).
        const WALL: u8 = 8;
        const SHUT_DOOR: u8 = 7;
        /// The column of half-metre cells the wall stands on, between the walker and its place, and the rows of
        /// its door, about the walker's line.
        const WALL_COLUMN: i32 = 14;
        const DOOR_ROWS: std::ops::RangeInclusive<i32> = 19..=21;
        /// The middle of the door's cells.
        const DOOR: Vec3 = Vec3::new(7.25, 10.25, 0.0);
        let (mut s, c) = walker();
        s.hide(c);
        s.data = Some(&COVERING);
        let ground = s.ground.as_mut().unwrap();
        for row in 0..40 {
            let kind = if DOOR_ROWS.contains(&row) { SHUT_DOOR } else { WALL };
            ground.set_kind(row, WALL_COLUMN, kind);
        }
        let door = s.w.add(ObjectType::Placeable, "door", "door", s.area, DOOR);
        move_to(&mut s, c, GOAL);
        until_over(&mut s, c);
        let ended = complete_events(&mut s, c);
        let [e] = ended.as_slice() else {
            panic!("{ended:?}");
        };
        assert_eq!(e.ints[..2], [MOVE_TO_LOCATION, PATH_ACTION_REQUIRED]);
        assert_eq!(e.objects[2], door);
        assert!(away(&s, c, GOAL) > 1.0, "short of the wall");
    }
}
