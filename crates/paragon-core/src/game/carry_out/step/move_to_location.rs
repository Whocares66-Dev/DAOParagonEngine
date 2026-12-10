//! A walk to a place (sub-action 14), and the move update every walk runs (`CSSubActionHandler::MoveUpdate`
//! 0x007A9130).
//!
//! For the game: a move to a location is three steps on the list, put there by its start
//! ([`move_to_location_start`], `Commands::MoveToLocationStart` 0x00745630): the wait of a group move's delay (36), the
//! walk (14) and the turn to the place's facing (42). A conversation's walk to its spot and an interaction's to its own
//! are walks of this kind too, with their own place.
//!
//! What this holds: [`MoveToLocation`], the walk's data (its place, its range, the weapon state its first run sets, its
//! move update's [`Walk`]).
//!
//! What happens, in order, in the walk's runs ([`run`]): the first run puts the place on the ground, has arrived where
//! the creature stands within the walk's band already, else sets the weapon state and asks its search; a later run
//! takes a new goal given in place (a follow's, a click's: [`retarget`]), then runs the move update ([`move_update`]):
//! the search still answering, the approach's countdown, a creature in the way, the path made longer, the walk part
//! (the move target, the step of a creature not drawn, who is in the way, a conversation's space kept), and the walk's
//! end in its band or at its path's end, a walker that stood too long failing.
//!
//! In the exe: `CSSubActionHandler::MoveToLocation` 0x007A99B0 and the move update 0x007A9130 it calls with the
//! parameter 7, as the approaches (`ApproachRanged` 0x007AA200, `ApproachMelee` 0x007AA560) call it.

use crate::ai::ai_level;
use crate::ai::drive;
use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::in_way::Verdict;
use crate::ai::movement;
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::ai::strafe;
use crate::game::approach;
use crate::game::approach::TIMEOUT;
use crate::game::carry_out;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::step::turn::Turning;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Search, Searching, Walk, Walked, Walking, grow_path, step_search};
use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::commands::CommandData;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::Subaction;
use crate::game::commands::queue;
use crate::math::Vec3;
use crate::scripting::delivery;
use crate::world::World;
use crate::world::objects::scene;
use crate::world::placement;

/// The speed (m/s) under which a walk whose path is walked counts as stopped: its command ends once the controller has
/// come to rest from its stop, not while it still slides.
const STOPPED_SPEED: f32 = 0.01;

/// script.ldf's `COMMAND_FAILED_INVALID_PATH`: the move update's standing count fails the walk with it
/// (0x007A9812-0x007A9830, [`crate::game::combat::melee_ring::Stall`]).
const INVALID_PATH: i32 = -4;

/// The index of sub-action 14's weapon-state mode in its data (`SetInteger(2, ..)` at 0x00745707).
const MODE_INT: usize = 2;

/// Sub-action 14's data: where it walks, within what band, with what weapon state.
#[derive(Clone, Debug)]
pub struct MoveToLocation {
    /// Vector 0, the place: its own for a conversation's or an interaction's walk; none for a move to a location's,
    /// whose data is a copy of its command's (0x00745630), so it is the command's place as it stands at the first run
    /// (a click or a follow writes the command's place and its flag 3 while the delay's wait runs).
    pub place: Option<Vec3>,
    /// Floats 0 and 1, the band's most and least, as given (the first run clamps them, `ClampRangeFloats` 0x007A2270).
    pub range: (f32, f32),
    /// Int 2, the weapon-state mode its start asked (`GetMovementMode` 0x00745250, CALL at 0x007456FB), which its first
    /// run hands to `SetWeaponState` (0x007A9B7E): 0 sets nothing.
    pub mode: i32,
    pub walk: Walk,
}

impl MoveToLocation {
    /// A walk of `range` to `place` (none for the command's own), its first run not yet made.
    pub fn new(place: Option<Vec3>, range: (f32, f32), mode: i32) -> Self {
        Self {
            place,
            range,
            mode,
            walk: Walk::default(),
        }
    }

    /// The data a save writes: int 2 the mode, floats 0 and 1, vector 0 an own place; flag 0 written cleared
    /// (`SubAction::Write` 0x00743C70 at 0x00743C9F), so a load sets the walk up again.
    pub(in crate::game::carry_out) fn write(&self, record: &mut Subaction) {
        record.data.set_ints(vec![0; MODE_INT + 1]);
        record.data.set_int(MODE_INT, self.mode);
        record.data.set_floats(vec![self.range.0, self.range.1]);
        record.data.set_vectors(self.place.into_iter().collect());
        record.data.set_flags(vec![0]);
    }

    /// The walk a save's record holds, to be set up again from where its creature stands.
    pub(in crate::game::carry_out) fn read(record: &Subaction) -> Self {
        let float = |i: usize| record.data.floats().get(i).copied().unwrap_or(0.0);
        Self::new(
            record.data.vectors().first().copied(),
            (float(0), float(1)),
            record.data.ints().get(MODE_INT).copied().unwrap_or(0),
        )
    }
}

/// `Commands::MoveToLocationStart` (0x00745630) for a creature: the wait of the command's delay (36 on its int, byte 0:
/// a group move's member sets off after it, #34), the walk on a copy of the command's data with int 2 the weapon-state
/// mode (14, `GetMovementMode` 0x00745250 at 0x007456FB), and the turn to its vector 1, the place's facing (42); a zero
/// facing, a click's or a follow's, turns not at all.
pub(in crate::game::carry_out) fn move_to_location_start(
    world: &World,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let delay = command
        .ints
        .get(crate::game::party::follow::MOVE_DELAY)
        .copied()
        .unwrap_or(0);
    let range = (
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let mode = drive::creature_movement_mode(world, object);
    let facing = command.location.map_or(Vec3::ZERO, |l| l.vector());
    vec![
        Entry::giving_way(SubAction::Wait { ms: delay }),
        Entry::giving_way(SubAction::MoveToLocation(MoveToLocation::new(None, range, mode))),
        Entry::giving_way(SubAction::Turn(Turning::facing(facing))),
    ]
}

/// One run of sub-action 14 (`CSSubActionHandler::MoveToLocation` 0x007A99B0): its first run ([`first_run`]), or a
/// retarget in place then the move update ([`move_update`]).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut MoveToLocation) -> Answer {
    if !step.walk.begun {
        return first_run(cx, host, step);
    }
    if step.walk.searching.is_none()
        && let Some(walked) = retarget(cx, host, &mut step.walk)
    {
        return answer(cx, host, &mut step.walk, walked);
    }
    let walked = move_update(cx, host, &mut step.walk, Walking::ToGoal);
    answer(cx, host, &mut step.walk, walked)
}

/// What sub-actions 14 and 15 (ApproachRanged) answer for their walk's run: arrived, it is done; with no path, the
/// command fails with -9 and the creature's PathBlocker or -4 (`World::no_path_status`), a move under way stopping
/// where it is.
pub(super) fn answer<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walked: Walked,
) -> Answer {
    match walked {
        Walked::GoingOn => Answer::GoingOn,
        Walked::Arrived => Answer::Done,
        Walked::Failed(status) => Answer::Failed(status),
        Walked::NoPath | Walked::Barred(_) => {
            walk.let_go(cx.game.world, host);
            Answer::Failed(cx.game.world.no_path_status(cx.object))
        }
    }
}

/// Sub-action 14's first run (flag 0 clear, 0x007A99B0) up to the move update: vector 0, the place, is put on the
/// ground (`CCArea::GroundHeight` 0x00685430 at 0x007A9A6C) and written to vectors 0 and 1; floats 0 and 1 are clamped
/// (`ClampRangeFloats` 0x007A2270 at 0x007A9A94). A creature already in their band about the place (`WithinBand`
/// 0x007A3090 at 0x007A9B53) answers 1 (0x007A9B66) with nothing else done. Else the weapon state is set from int 2
/// over the legs (`SetWeaponState(creature, int 2, 1)` at 0x007A9B7E) and the search is asked: its first call switches
/// off the auto-cancel modes (0x007A9B96), chooses the goal (`SetApproachGoal` 0x007A6CA0 at 0x007A9BA4), sets float 2
/// to float 0 less float 1 (0x007A9AEC) and runs the move update (0x007A9BB9), as every later run does alone (the JNZ
/// at 0x007A9A10). A move to a location's first run takes the command's flag 3, a retarget given while its delay ran:
/// its own search is that retarget's (0x007A6D82, 0x007A9307).
///
/// Left out: the -3 for a null creature, sub-action or data (0x007A99DA) and for a creature in no area (0x007A9A03),
/// which no start passes (each adds sub-action 14 for a creature it has, with data it made) and no command's step meets
/// (it runs for the creatures of the world's areas); flag 7's sight (`Combat::LineOfSightToPoint` at 0x007A9B1B), a
/// flag none of the data run here has (`CommandMoveToLocation` 0x0066F080 sets flags 1 and 10, `QueueMoveToLocation`
/// 0x0069EF30 flags 1, 6, 9 and 12, `Commands::StartConversationStart` 0x007452A0 flag 1); and vector 2, the standing
/// count's last place (0x007A9A3D), which the move update's search block places itself ([`step_search`]).
fn first_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut MoveToLocation) -> Answer {
    let object = cx.object;
    step.walk.begun = true;
    let command = cx.game.world.orders_mut(object).and_then(|o| o.current.as_mut());
    let location_move = command.as_ref().is_some_and(|c| c.kind == MOVE_TO_LOCATION);
    let place = match (step.place, command) {
        (Some(place), _) => Some(place),
        (None, Some(c)) => {
            c.set_flag(crate::game::commands::FLAG_REGOAL, false);
            c.location.map(|l| l.position)
        }
        (None, None) => None,
    };
    let Some(place) = place else {
        return Answer::Failed(carry_out::no_target_status(MOVE_TO_LOCATION));
    };
    // A walk to a place arms no approach countdown (only the approaches read it, `ApproachTimedOut` 0x007A2210).
    if host.parts().0.approach_timer.is_some() {
        host.carrying_mut().approach_timer = None;
    }
    let place = place
        .xy()
        .extend(cx.game.tables().ground_height(place).unwrap_or(place.z));
    let (most, least) = approach::clamp_range(step.range.0, step.range.1);
    if melee_ring::within_band(host.here().xy(), place.xy(), most, least) {
        return arrived(cx, host, &mut step.walk);
    }
    host.set_weapon_state(cx.game.world, object, step.mode, cx.now);
    // #34: kept for a retarget in place, as asked: the command's place is what a retarget is compared with.
    step.walk.asked = location_move.then_some(place);
    step.walk.searching = Some(Searching::new(Search::First, place, (most, least)));
    let walked = step_search(cx, host, &mut step.walk, Walking::ToGoal);
    answer(cx, host, &mut step.walk, walked)
}

/// #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's on a move under way): the
/// same step, its way found again from where it is, run or walked as it now says. A walker waiting for a creature in
/// its way takes no new goal until the wait is out: the move update answers 0 at its head in state 4, flag 3 or not
/// (0x007A9190). The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226,
/// "What the move does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed,
/// the movement state not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0; 0x00A62890
/// puts a new empty path object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new search, call 1
/// in this update. Its straight walk (Direct, before the driver) answers 1 at once, so a re-follow over open ground
/// walks on now; a search whose answer is not due (the setup's 4, DAOLib dev/PATHFINDING.md "Every walk's search, its
/// answers and a retarget") holds it 1 or 2 updates ([`step_search`]). Meanwhile the walker goes on to the waypoint it
/// was walking to, its movement state kept (`HoldAtWaypoint` 0x00A62BC0 before the free, `FinishDirectPath` 0x00A62C30
/// on the fresh call's 4). None where no new goal was given.
fn retarget<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Option<Walked> {
    let object = cx.object;
    if !walk.moving || matches!(host.parts().0.blocked, Blocked::Waiting(_)) || walk.asked.is_none() {
        return None;
    }
    let to = cx
        .game
        .world
        .orders_mut(object)
        .and_then(|o| o.current.as_mut())
        .and_then(|c| {
            let to = c
                .location
                .filter(|_| c.kind == MOVE_TO_LOCATION && c.flag(crate::game::commands::FLAG_REGOAL))?
                .position;
            // The request clears flag 3 (0x007A9307).
            c.set_flag(crate::game::commands::FLAG_REGOAL, false);
            Some(to)
        })?;
    walk.asked = Some(to);
    walk.searching = Some(Searching::new(Search::Retarget, to, (0.0, 0.0)));
    Some(step_search(cx, host, walk, Walking::ToGoal))
}

/// The move update of a walk under way (0x007A9130 for its sub-action, after the sub-action's own tests): its search
/// while one is under way; its timeout; the creature in its way; the re-path; the path still growing; the walk part;
/// the band or the path's end; the standing count. Arrived when its path is walked and the creature has stopped.
pub(super) fn move_update<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
) -> Walked {
    let (object, now) = (cx.object, cx.now);
    // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath
    // once an update, the search keeping its ends): neither walking nor counting the standing until it answers. A door
    // opened meanwhile (the use before it, whose USE the door's script answers at the next update's event pass) is open
    // to it (#259, #263).
    if walk.searching.is_some() {
        return step_search(cx, host, walk, walking);
    }
    if host.approach_timed_out() {
        fail_walk(cx, host, "times out");
        return Walked::Failed(TIMEOUT);
    }
    // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
    // `crate::ai::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head (0x007A9190):
    // nothing walks, no standing is counted, no arrival.
    let blocked = host.parts().0.blocked;
    if matches!(blocked, Blocked::Waiting(_)) {
        return hold_fails(cx, host);
    }
    // State 2: its way searched afresh to the same goal (0x007A9190 forces flag 3; 0x007A9240), the standing count kept
    // (0x007A9250 resets it only for another state). So is a walk whose path a stop from outside its command dropped (a
    // hard stop, an effect's pose, a conversation's start: departure, the exe's `HardStop` 0x00A63AF0 keeps the path,
    // which the walk's next run walks on, where Paragon's stops drop it).
    let lost = walk.moving && host.parts().1.path.is_empty();
    if blocked == Blocked::Repath || lost {
        let goal = walk.goal.or_else(|| host.parts().1.path.last().copied());
        if let Some(goal) = goal {
            host.say(format!("{now:.2} s: object {object} searches its way again"));
            walk.searching = Some(Searching::new(Search::Repath, goal, (0.0, 0.0)));
            return step_search(cx, host, walk, walking);
        }
    }
    // A path the search is still making longer takes this update's call of RequestPath (flag 4, the move update's
    // search block after its waiting and re-path tests and before its walk part, 0x007A9240-0x007A93D5); a 4 or a
    // failure returns before the walk part.
    if let Some(walked) = grow_path(cx, host, walk) {
        return walked;
    }
    let met_controlled = walk_part(cx, host);
    let here = standing_at(cx, host);
    // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update
    // each frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1,
    // 0x007A9770): not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before
    // the update on the later runs of ApproachMelee.
    let in_band = walk.band.is_some_and(|b| b.holds(here.xy()));
    if in_band {
        host.controller_mut().stop_movement(true);
    } else if met_controlled {
        walk.band = None;
    } else if let Some(walked) = stands(cx, host, walk, here) {
        return walked;
    }
    arrived_walk(cx, host, walk)
}

/// The move update's walk part, common to every walk (0x007A93F6 to 0x007A961A): the move target taken, a creature not
/// drawn stepped, who is in the way looked at, and a conversation's space kept. Whether the walker met the controlled
/// creature.
pub(super) fn walk_part<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
    let object = cx.object;
    let was = standing_at(cx, host);
    take_move_target(cx, host, was);
    step_undrawn(cx, host, cx.update_ms);
    let here = standing_at(cx, host);
    let met_controlled = in_the_way(cx, host, here);
    // The move update's walk part then keeps the walker out of a conversation's space (`KeepWalkerOutOfConversation`
    // 0x007A3B90, called at 0x007A961A after the in-the-way reaction): in the dialogue mode only, a walker outside the
    // box whose point two personal spaces ahead (`CCCreature::PersonalSpace` 0x006A21A0, slot 0x9C) is inside it is
    // held, state 4 with a timer of 0x7FFFFFFF, and listed for the mode's leave.
    let w = host.parts().1;
    if cx.game.world.game_mode_controller().mode() == crate::gui::GameMode::Dialog && w.path.get(w.next).is_some() {
        let appearance = cx.game.world.model_state(object).map_or(0, |o| o.appearance);
        let space = reach::per_space_of(cx.game.tables(), appearance);
        let forward = host.forward();
        let state = host.parts().0.blocked.state();
        if cx
            .game
            .world
            .conversation_state_mut()
            .keep_out
            .keep_walker_out_of_conversation(true, Some(state), object, here.xy(), forward.xy(), space)
        {
            host.carrying_mut().blocked.keep();
        }
    }
    met_controlled
}

/// A walk's end with a failure: the walk dropped with no stop clip (the move's end, `MoveToLocationEnd` 0x00746D60),
/// the pause played; the step answers the failure, which ends the command.
pub(super) fn fail_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, line: &str) {
    let (object, now) = (cx.object, cx.now);
    host.controller_mut().drop_walk();
    host.play_pause(cx.game.world);
    host.say(format!("{now:.2} s: object {object} {line}"));
}

/// The move update's answer 0 (going on) is -8 where hold position blocks the creature (FilterMoveResult 0x007A3190 at
/// 0x007A9190, 0x007A96B5 and 0x007A9894; [`crate::game::commands::queue::filter_move_result`]): the walk ends as a
/// stall's does.
fn hold_fails<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Walked {
    let disabled = crate::game::combat::ability::DISABLED;
    if queue::filter_move_result(cx.game.world, cx.game.tables(), cx.object, 0) != disabled {
        return Walked::GoingOn;
    }
    fail_walk(cx, host, "is held in position");
    Walked::Failed(disabled)
}

/// A walk ended in its band, at its path's end or on the controlled creature: the walker stops dead, the pause fading
/// in (the anim controller's stop with no clip goes to its idle, `EndTransition` 0x00A6BF70; a run's stop clip hands
/// back to the pause itself), and the step is done: what follows it on the list (a move's turn, a use, a talk) runs
/// with the time the walk left.
fn arrived_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Walked {
    walk.moving = false;
    walk.band = None;
    if host.parts().0.approach_timer.is_some() {
        host.carrying_mut().approach_timer = None;
    }
    let (object, now) = (cx.object, cx.now);
    announce(host, format!("{now:.2} s: object {object} arrives"));
    if host.parts().1.anim.held().is_none() {
        host.enter_idle(cx.game.world);
    }
    Walked::Arrived
}

/// A walk whose first run found its creature within its band already: done, as a walk that arrived.
pub(super) fn arrived<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Answer {
    arrived_walk(cx, host, walk);
    Answer::Done
}

/// The least a step must move the creature, squared metres, for the world to take its direction as the creature's
/// move direction: under it the direction of the last step that moved is kept.
const MOVED_SQUARED: f32 = 1e-10;

/// The move update's own step of a creature that is not drawn (0x007A9130, 0x007A94EC to 0x007A9521): its movement
/// controller is updated here, on the creature's own timer step (the frame's +0x30 from `ObjectTimer` +8, 0x007A9499),
/// and the creature is put where the controller says (`CCObject::SetPosition` with no capsule step, 0x007A9516, which
/// snaps a move over 0.05 m to the ground) and faced as the controller faces (`CCObject::SetOrientation` 0x00694CE0,
/// the call at 0x007A9521). A creature that is drawn is stepped by its own update in the client pass, not here. What
/// the snap's search reads of a mover (`World::moving`, `World::move_direction`) is kept as the walk system keeps it
/// for a creature drawn.
fn step_undrawn<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) {
    let object = cx.object;
    if scene::controller_drawn(cx.game.world, object) || !cx.game.world.movement_enabled(object) {
        return;
    }
    let Some(was) = cx.game.world.place(object).map(|o| o.position) else {
        return;
    };
    let combat_speed = host.combat_speed(cx.game.world);
    let column = host.parts().1.speed_column(combat_speed);
    let pace = movement::get_speed(cx.game.world, cx.game.tables(), object, column);
    let (moved, moving, facing) = {
        let world = &*cx.game.world;
        let w = host.controller_mut();
        let target = w.move_target;
        let aim = |from: Vec3| target.map(|t| strafe::direction_to_target(from, strafe::aim_point(world, t, from)));
        let mut frame = UndrawnFrame {
            ms: update_ms as i32,
            position: was,
            pace,
            in_combat: combat_speed,
            aim: &aim,
        };
        let updated = w.update_undrawn(&mut frame);
        (
            updated.then_some(frame.position),
            w.is_moving(true, false),
            w.orientation,
        )
    };
    let world = &mut *cx.game.world;
    if moving {
        world.set_moving(object, true);
    } else {
        world.set_moving(object, false);
        world.remove_move_direction(object);
    }
    if let Some(to) = moved {
        let stepped = (to - was).xy();
        if stepped.length_squared() > MOVED_SQUARED {
            world.insert_move_direction(object, stepped);
        }
        delivery::through_functions(cx.game, |f| {
            placement::set_position(f.game.world, f.game.tables(), object, to, false);
        });
    }
    if let Some(o) = cx.game.world.place_mut(object) {
        o.orientation = facing;
    }
}

/// The walk part's move target, before the controller's frame is made (0x007A93F6 to 0x007A9488, ahead of the frame at
/// 0x007A9494): the attack target where it is within the approach range of the move's goal
/// (`IsWithinCombatApproachRange` with the goal, the facing not checked, then `SetMoveTarget` 0x007A3400 at
/// 0x007A9430), else none (`ClearMoveTarget` 0x00742D30); a creature with the strafe clips only. A walk whose data has
/// flag 2 set (a use's) is not asked and clears it (`JNZ 0x007a9482`). So the step a creature not drawn takes in this
/// run already faces the target it took.
fn take_move_target<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, here: Vec3) {
    let object = cx.object;
    let no_move_target = cx
        .game
        .world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(crate::ai::strafe::walk_takes_no_move_target);
    let strafes = host.strafes();
    if no_move_target {
        if host.parts().1.move_target.is_some() {
            host.controller_mut().clear_move_target();
        }
    } else if strafes {
        let w = host.parts().1;
        let goal = w.path.last().copied().unwrap_or(here);
        let target = strafe::within_approach_range(
            cx.game.world,
            cx.game.tables(),
            object,
            goal,
            false,
            w.move_target.is_some(),
        );
        if w.move_target != target {
            host.controller_mut().take_move_target(target);
        }
    }
}

/// Where the creature is for the move update: a creature drawn where its body is drawn; one not drawn where the world
/// has it, its own step having put it there ([`step_undrawn`]).
fn standing_at<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>) -> Vec3 {
    let drawn = scene::controller_drawn(cx.game.world, cx.object);
    let placed = cx.game.world.place(cx.object).map(|o| o.position);
    placed.filter(|_| !drawn).unwrap_or_else(|| host.here())
}

/// The walk part's look at who is in its way (0x007A95DF: out of combat 0x007A3810, then 0x007A3A20 on 1; in combat
/// 0x007A8FF0), from the walker's place toward its next waypoint. A follow move (flag 12) the controlled creature
/// blocks is stopped and done (0x006A9430(1), the move update's 1): its path dropped, it ends as an arrival does, once
/// stopped. Whether it met the controlled creature.
fn in_the_way<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, here: Vec3) -> bool {
    let (object, now) = (cx.object, cx.now);
    let w = host.parts().1;
    let Some(next) = w.path.get(w.next).copied() else {
        return false;
    };
    let current = cx.game.world.orders(object).and_then(|o| o.current.as_ref());
    let follow = current.is_some_and(|c| c.flag(in_way::FLAG_FOLLOW));
    let in_combat = approach::is_in_combat(cx.game.world, object);
    let mut blocked = host.parts().0.blocked;
    let verdict = in_way::step(
        cx.game,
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
    if host.parts().0.blocked != blocked {
        host.carrying_mut().blocked = blocked;
    }
    let met = verdict == Verdict::Done;
    if met {
        host.controller_mut().stop_movement(true);
    }
    match verdict {
        Verdict::Done => host.say(format!("{now:.2} s: object {object} met the controlled creature")),
        Verdict::Blocked => host.say(format!("{now:.2} s: object {object} blocked: {blocked:?}")),
        _ => {}
    }
    met
}

/// A walk not in its band: standing too long fails it; a walk still going holds (the hold position's -8). None where
/// the walk has ended its moving and goes on to its arrival.
fn stands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk, here: Vec3) -> Option<Walked> {
    let object = cx.object;
    // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in the
    // move update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under 300 ms (2
    // s out of combat) (DAOLib dev/TURN_BASED.md, [`crate::game::combat::melee_ring::Stall`]); a use's walk is
    // ApproachMelee's, the same update. A move to an object's update counts the same way: the command adds sub-action 4
    // for a placeable or 15 for another object (`MoveToObjectStart` 0x00746F00), and the approaches that run them
    // (`ApproachMelee` 0x007AA560 at 0x007AA7CC, `ApproachRanged` 0x007AA200 at 0x007AA546) call 0x007A9130 with the
    // parameter 7, as `MoveToLocation` does (0x007A9BB9). Slot 33's arrival is tested each update, so a use held short
    // of its spot (the Fade's jump portals) has arrived before this.
    let quick = approach::quick_stall(cx.game.world, object);
    let level = ai_level::ai_level(cx.game.world, object);
    let w = host.parts().1;
    let walking = w.next < w.path.len();
    if (walk.band.is_some() || walking) && walk.stall.stood(here.xy(), cx.update_ms, quick, level) {
        fail_walk(cx, host, "stood too long");
        return Some(Walked::Failed(INVALID_PATH));
    }
    let w = host.parts().1;
    if walk.band.is_some() || walking || w.speed > STOPPED_SPEED || w.turning.is_some() {
        return Some(hold_fails(cx, host));
    }
    None
}
