//! A walk to a place (sub-action 14), and the move update every walk runs (`CSSubActionHandler::MoveUpdate` 0x007A9130).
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
//! the creature stands within the walk's band already, else sets the weapon state and asks its search; a later run takes
//! a new goal given in place (a follow's, a click's: [`retarget`]), then runs the move update ([`move_update`]): the search
//! still answering, the approach's countdown, a creature in the way, the path made longer, the walk part (the move
//! target, the step of a creature not drawn, who is in the way, a conversation's space kept), and the walk's end in its
//! band or at its path's end, a walker that stood too long failing.
//!
//! In the exe: `CSSubActionHandler::MoveToLocation` 0x007A99B0 and the move update 0x007A9130 it calls with the parameter
//! 7, as the approaches (`ApproachRanged` 0x007AA200, `ApproachMelee` 0x007AA560) call it.

use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::in_way::Verdict;
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::game::approach;
use crate::game::approach::TIMEOUT;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::step::turn::Turning;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Search, Searching, Walk, Walked, Walking, grow_path, step_search};
use crate::game::commands::CommandData;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::Subaction;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;

/// The speed (m/s) under which a walk whose path is walked counts as stopped: its command ends once the controller has come
/// to rest from its stop, not while it still slides.
const STOPPED_SPEED: f32 = 0.01;

/// script.ldf's `COMMAND_FAILED_INVALID_PATH`: the move update's standing count fails the walk with it (0x007A9812-0x007A9830,
/// [`crate::game::combat::melee_ring::Stall`]).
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
    /// Int 2, the weapon-state mode its start asked (`GetMovementMode` 0x00745250, CALL at 0x007456FB), which its first run
    /// hands to `SetWeaponState` (0x007A9B7E): 0 sets nothing.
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
        record.ints = vec![0; MODE_INT + 1];
        record.ints[MODE_INT] = self.mode;
        record.floats = vec![self.range.0, self.range.1];
        record.vectors = self.place.into_iter().collect();
        record.flags = vec![false];
    }

    /// The walk a save's record holds, to be set up again from where its creature stands.
    pub(in crate::game::carry_out) fn read(record: &Subaction) -> Self {
        let float = |i: usize| record.floats.get(i).copied().unwrap_or(0.0);
        Self::new(
            record.vectors.first().copied(),
            (float(0), float(1)),
            record.ints.get(MODE_INT).copied().unwrap_or(0),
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
    let mode = crate::ai::drive::creature_movement_mode(world, object);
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

/// What sub-action 14 answers for its walk's run: arrived, it is done; with no path, the command fails with -9 and the
/// creature's PathBlocker or -4 (`World::no_path_status`), a move under way stopping where it is.
fn answer<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk, walked: Walked) -> Answer {
    match walked {
        Walked::GoingOn => Answer::GoingOn,
        Walked::Arrived => Answer::Done,
        Walked::Failed(status) => Answer::Failed(status),
        Walked::NoPath => {
            walk.let_go(host);
            Answer::Failed(cx.f.world.no_path_status(cx.object))
        }
    }
}

/// Sub-action 14's first run (flag 0 clear, 0x007A99B0) up to the move update: vector 0, the place, is put on the ground
/// (`CCArea::GroundHeight` 0x00685430 at 0x007A9A6C) and written to vectors 0 and 1; floats 0 and 1 are clamped
/// (`ClampRangeFloats` 0x007A2270 at 0x007A9A94). A creature already in their band about the place (`WithinBand`
/// 0x007A3090 at 0x007A9B53) answers 1 (0x007A9B66) with nothing else done. Else the weapon state is set from int 2 over
/// the legs (`SetWeaponState(creature, int 2, 1)` at 0x007A9B7E) and the search is asked: its first call switches off the
/// auto-cancel modes (0x007A9B96), chooses the goal (`SetApproachGoal` 0x007A6CA0 at 0x007A9BA4), sets float 2 to float 0
/// less float 1 (0x007A9AEC) and runs the move update (0x007A9BB9), as every later run does alone (the JNZ at 0x007A9A10).
/// A move to a location's first run takes the command's flag 3, a retarget given while its delay ran: its own search is
/// that retarget's (0x007A6D82, 0x007A9307).
///
/// Left out: the -3 for a null creature, sub-action or data (0x007A99DA) and for a creature in no area (0x007A9A03), which
/// no start passes (each adds sub-action 14 for a creature it has, with data it made) and no command's step meets (it runs
/// for the creatures of the world's areas); flag 7's sight (`Combat::LineOfSightToPoint` at 0x007A9B1B), a flag none of the
/// data run here has (`CommandMoveToLocation` 0x0066F080 sets flags 1 and 10, `QueueMoveToLocation` 0x0069EF30 flags 1, 6,
/// 9 and 12, `Commands::StartConversationStart` 0x007452A0 flag 1); and vector 2, the standing count's last place
/// (0x007A9A3D), which the move update's search block places itself ([`step_search`]).
fn first_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut MoveToLocation) -> Answer {
    let object = cx.object;
    step.walk.begun = true;
    let command = cx.f.world.get_mut(object).and_then(|o| o.current.as_mut());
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
        return Answer::Failed(crate::game::carry_out::no_target_status(MOVE_TO_LOCATION));
    };
    // A walk to a place arms no approach countdown (only the approaches read it, `ApproachTimedOut` 0x007A2210).
    host.parts().0.approach_timer = None;
    let place = place
        .xy()
        .extend(cx.ctx.data.and_then(|d| d.ground_height(place)).unwrap_or(place.z));
    let (most, least) = approach::clamp_range(step.range.0, step.range.1);
    if crate::game::combat::melee_ring::within_band(host.here().xy(), place.xy(), most, least) {
        return arrived(cx, host, &mut step.walk);
    }
    host.set_weapon_state(cx.f.world, object, step.mode, cx.now);
    // #34: kept for a retarget in place, as asked: the command's place is what a retarget is compared with.
    step.walk.asked = location_move.then_some(place);
    step.walk.searching = Some(Searching::new(Search::First, place, (most, least)));
    let walked = step_search(cx, host, &mut step.walk, Walking::ToGoal);
    answer(cx, host, &mut step.walk, walked)
}

/// #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's on a move under way): the same
/// step, its way found again from where it is, run or walked as it now says. A walker waiting for a creature in its way
/// takes no new goal until the wait is out: the move update answers 0 at its head in state 4, flag 3 or not (0x007A9190).
/// The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226, "What the move
/// does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed, the movement state
/// not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0; 0x00A62890 puts a new empty path
/// object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new search, call 1 in this update. Its straight
/// walk (Direct, before the driver) answers 1 at once, so a re-follow over open ground walks on now; a search whose answer
/// is not due (the setup's 4, DAOLib dev/PATHFINDING.md "Every walk's search, its answers and a retarget") holds it 1 or 2
/// updates ([`step_search`]). Meanwhile the walker goes on to the waypoint it was walking to, its movement state kept
/// (`HoldAtWaypoint` 0x00A62BC0 before the free, `FinishDirectPath` 0x00A62C30 on the fresh call's 4). None where no new
/// goal was given.
fn retarget<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Option<Walked> {
    let object = cx.object;
    if !walk.moving || matches!(host.parts().0.blocked, Blocked::Waiting(_)) || walk.asked.is_none() {
        return None;
    }
    let to =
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
                Some(to)
            })?;
    walk.asked = Some(to);
    walk.searching = Some(Searching::new(Search::Retarget, to, (0.0, 0.0)));
    Some(step_search(cx, host, walk, Walking::ToGoal))
}

/// The move update of a walk under way (0x007A9130 for its sub-action, after the sub-action's own tests): its search
/// while one is under way; its timeout; the creature in its way; the re-path; the path still growing; the walk part; the
/// band or the path's end; the standing count. Arrived when its path is walked and the creature has stopped.
pub(super) fn move_update<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
) -> Walked {
    let (object, now) = (cx.object, cx.now);
    // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath once
    // an update, the search keeping its ends): neither walking nor counting the standing until it answers. A door opened
    // meanwhile (the use before it, whose USE the door's script answers at the next update's event pass) is open to it
    // (#259, #263).
    if walk.searching.is_some() {
        return step_search(cx, host, walk, walking);
    }
    if host.parts().0.approach_timed_out() {
        fail_walk(cx, host, "times out");
        return Walked::Failed(TIMEOUT);
    }
    // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
    // `crate::ai::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head (0x007A9190): nothing
    // walks, no standing is counted, no arrival.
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
    // A path the search is still making longer takes this update's call of RequestPath (flag 4, the move update's search
    // block after its waiting and re-path tests and before its walk part, 0x007A9240-0x007A93D5); a 4 or a failure returns
    // before the walk part.
    if let Some(walked) = grow_path(cx, host, walk) {
        return walked;
    }
    let met_controlled = walk_part(cx, host);
    let here = standing_at(cx, host);
    // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update each
    // frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1, 0x007A9770):
    // not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before the update on the
    // later runs of ApproachMelee.
    let in_band = walk.band.is_some_and(|b| b.holds(here.xy()));
    if in_band {
        host.parts().1.stop_movement(true);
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
    met_controlled
}

/// A walk's end with a failure: the walk dropped with no stop clip (the move's end, `MoveToLocationEnd` 0x00746D60), the
/// pause played; the step answers the failure, which ends the command.
pub(super) fn fail_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, line: &str) {
    let (object, now) = (cx.object, cx.now);
    host.parts().1.drop_walk();
    host.play_pause();
    host.say(format!("{now:.2} s: object {object} {line}"));
}

/// The move update's answer 0 (going on) is -8 where hold position blocks the creature (FilterMoveResult 0x007A3190 at
/// 0x007A9190, 0x007A96B5 and 0x007A9894; [`crate::game::commands::queue::filter_move_result`]): the walk ends as a stall's
/// does.
fn hold_fails<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Walked {
    let disabled = crate::game::combat::ability::DISABLED;
    if crate::game::commands::queue::filter_move_result(cx.f.world, cx.ctx.data, cx.object, 0) != disabled {
        return Walked::GoingOn;
    }
    fail_walk(cx, host, "is held in position");
    Walked::Failed(disabled)
}

/// A walk ended in its band, at its path's end or on the controlled creature: the walker stops dead, the pause fading in
/// (the anim controller's stop with no clip goes to its idle, `EndTransition` 0x00A6BF70; a run's stop clip hands back to
/// the pause itself), and the step is done: what follows it on the list (a move's turn, a use, a talk) runs with the time
/// the walk left.
fn arrived_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Walked {
    walk.moving = false;
    walk.band = None;
    host.parts().0.approach_timer = None;
    let (object, now) = (cx.object, cx.now);
    announce(host, format!("{now:.2} s: object {object} arrives"));
    if host.parts().1.anim.held().is_none() {
        host.enter_idle();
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
    }
    match verdict {
        Verdict::Done => host.say(format!("{now:.2} s: object {object} met the controlled creature")),
        Verdict::Blocked => host.say(format!("{now:.2} s: object {object} blocked: {blocked:?}")),
        _ => {}
    }
    met
}

/// A walk not in its band: standing too long fails it; a walk still going holds (the hold position's -8). None where the
/// walk has ended its moving and goes on to its arrival.
fn stands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk, here: Vec3) -> Option<Walked> {
    let object = cx.object;
    // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in the move
    // update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under 300 ms (2 s out of
    // combat) (DAOLib dev/TURN_BASED.md, [`crate::game::combat::melee_ring::Stall`]); a use's walk is ApproachMelee's, the
    // same update. A move to an object's update counts the same way: the command adds sub-action 4 for a placeable or 15 for
    // another object (`MoveToObjectStart` 0x00746F00), and the approaches that run them (`ApproachMelee` 0x007AA560 at
    // 0x007AA7CC, `ApproachRanged` 0x007AA200 at 0x007AA546) call 0x007A9130 with the parameter 7, as `MoveToLocation`
    // does (0x007A9BB9). Slot 33's arrival is tested each update, so a use held short of its spot (the Fade's jump portals)
    // has arrived before this.
    let quick = approach::quick_stall(cx.f.world, object);
    let level = crate::ai::ai_level::ai_level(cx.f.world, object);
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

/// The walk's contract tests, at the boundary a script sees (the commands page's properties 5, 9 and 11 for a walk): a
/// creature not drawn, walked by its move's own runs, and a drawn one, walked by its movement controller's update in the
/// client pass with the stage's clips ([`Stage::animate`]). The walk through places (sub-action 52) has its own beside
/// its step, on these fixtures.
#[cfg(test)]
pub(super) mod tests {
    use super::INVALID_PATH;
    use crate::ai::in_way::Blocked;
    use crate::ai::movement::Motion;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::commands::contract_tests::{FRAME_MS, STOP_LENGTH_MS, STOP_TRAVEL, Stage, on};
    use crate::game::commands::{
        COMMAND_COMPLETE, CommandData, FLAG_DEACTIVATE, Location, MOVE_TO_LOCATION, SUCCESSFUL,
    };
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_WAIT, GET_COMMAND_QUEUE_SIZE, SET_LOCAL_INT};
    use crate::scripting::events::EventData;
    use crate::scripting::machine::Op;
    use crate::scripting::value::{OBJECT_INVALID, Value};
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
    pub(in crate::game::carry_out::step) const MOST_FRAMES: usize = 400;

    /// A walk grid of open ground, 20 m a side in half-metre cells.
    fn open_ground() -> WalkGrid {
        let side = 40;
        WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
    }

    /// A stage on open ground with a creature at [`START`] that walks at [`WALK_SPEED`].
    pub(in crate::game::carry_out::step) fn walker() -> (Stage, u32) {
        let mut s = Stage::new();
        s.give_ground(open_ground());
        let c = s.creature(START);
        s.bodies.get_mut(&c).unwrap().controller.walk_speed = WALK_SPEED;
        (s, c)
    }

    /// [`walker`] whose creature walks as a drawn one ([`Stage::animate`]).
    pub(in crate::game::carry_out::step) fn drawn_walker() -> (Stage, u32) {
        let (mut s, c) = walker();
        s.animate(c);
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
    pub(in crate::game::carry_out::step) fn until_over(s: &mut Stage, c: u32) -> usize {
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
    pub(in crate::game::carry_out::step) fn away(s: &Stage, c: u32, from: Vec3) -> f32 {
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
        o.creature.combat.set_attack_target(Some(foe));
        o.creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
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

    /// A stop from outside the command (`MovementController::HardStop` 0x00A63AF0, as a conversation's start, an effect's
    /// pose or a death asks it) leaves the move under way: the exe keeps the path, which the move's next run walks on;
    /// Paragon's stop drops it, and the walk searches its goal afresh and walks on to it, its command ending with success.
    #[test]
    fn a_walk_whose_path_a_hard_stop_dropped_walks_on_to_its_place() {
        /// How far the walker is on its way when it is stopped, metres.
        const ON_ITS_WAY: f32 = 1.0;
        let (mut s, c) = walker();
        s.hide(c);
        move_to(&mut s, c, GOAL);
        let mut frames = 0;
        while away(&s, c, START) < ON_ITS_WAY {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never on its way");
        }
        let controller = &mut s.bodies.get_mut(&c).unwrap().controller;
        controller.clear_path();
        controller.hard_stop();
        until_over(&mut s, c);
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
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
    /// COMMAND_FAILED_PATH_ACTION_REQUIRED, and its COMMAND_COMPLETE names the door; for a creature drawn as for one not
    /// (the search answers before either takes a step).
    #[test]
    fn a_walk_barred_by_a_shut_door_fails_with_minus_nine_and_its_complete_event_names_the_door() {
        /// The grid's cell kinds of a wall and of a shut door (`ai/pathfinding/grid.rs`).
        const WALL: u8 = 8;
        const SHUT_DOOR: u8 = 7;
        /// The column of half-metre cells the wall stands on, between the walker and its place, and the rows of
        /// its door, about the walker's line.
        const WALL_COLUMN: i32 = 14;
        const DOOR_ROWS: std::ops::RangeInclusive<i32> = 19..=21;
        /// The middle of the door's cells.
        const DOOR: Vec3 = Vec3::new(7.25, 10.25, 0.0);
        for drawn in [false, true] {
            let (mut s, c) = if drawn { drawn_walker() } else { walker() };
            if !drawn {
                s.hide(c);
            }
            s.data = Some(&COVERING);
            let ground = s.w.walk_grid_mut(s.area).unwrap();
            for row in 0..40 {
                let kind = if DOOR_ROWS.contains(&row) { SHUT_DOOR } else { WALL };
                ground.set_kind(row, WALL_COLUMN, kind);
            }
            let door = s.w.add(ObjectType::Placeable, "door", "door", s.area, DOOR);
            move_to(&mut s, c, GOAL);
            until_over(&mut s, c);
            let ended = complete_events(&mut s, c);
            let [e] = ended.as_slice() else {
                panic!("drawn {drawn}: {ended:?}");
            };
            assert_eq!(e.ints[..2], [MOVE_TO_LOCATION, PATH_ACTION_REQUIRED], "drawn {drawn}");
            assert_eq!(e.objects[2], door, "drawn {drawn}");
            assert!(away(&s, c, GOAL) > 1.0, "short of the wall, drawn {drawn}");
        }
    }

    /// script.ldf's COMMAND_FAILED_PATH_ACTION_REQUIRED.
    const PATH_ACTION_REQUIRED: i32 = -9;

    /// Commands' property 5 for a creature in the way: -9 is only the path search's answer 6 (`MoveUpdate` 0x007A9130
    /// at 0x007A92F8), and its blocker only a placeable covering the barred place (`CCCreature::PathBlocker` 0x006A7E10
    /// looks at the area's placeables alone). A creature standing on a drawn walker's way is the in-the-way pass's
    /// (0x007A95DF: `HandleCreaturesInTheWay` 0x007A3810, then `ReactToCreatureInTheWay` 0x007A3A20): the walker waits
    /// or searches its way again short of it, and its move goes on; once the creature is gone the walker arrives, and its
    /// COMMAND_COMPLETE says success and names no blocker.
    #[test]
    fn a_creature_in_a_drawn_walkers_way_holds_its_move_and_never_fails_it_with_minus_nine() {
        /// Where the creature in the way stands: on the walker's line, halfway.
        const IN_THE_WAY: Vec3 = Vec3::new(7.0, 10.0, 0.0);
        let (mut s, c) = drawn_walker();
        let blocker = s.creature(IN_THE_WAY);
        move_to(&mut s, c, GOAL);
        // Past the settling every fresh search begins with (0x007A92A7), the walker meets the creature.
        for _ in 0..MOST_FRAMES {
            if matches!(s.bodies[&c].carrying.blocked, Blocked::Waiting(_) | Blocked::Repath) {
                break;
            }
            s.frame(FRAME_MS);
        }
        let blocked = s.bodies[&c].carrying.blocked;
        assert!(
            matches!(blocked, Blocked::Waiting(_) | Blocked::Repath),
            "it waits or searches again: {blocked:?}"
        );
        assert!(away(&s, c, IN_THE_WAY) > 0.0 && s.w.get(c).unwrap().position.x < IN_THE_WAY.x);
        assert!(complete_events(&mut s, c).is_empty(), "its move goes on");
        s.w.destroy(blocker);
        until_over(&mut s, c);
        let ended = complete_events(&mut s, c);
        let [e] = ended.as_slice() else {
            panic!("{ended:?}");
        };
        assert_eq!(e.ints[..2], [MOVE_TO_LOCATION, SUCCESSFUL]);
        assert_eq!(e.objects[2], OBJECT_INVALID);
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
    }

    /// The drawn twin of the walk's arrival (property 4 for a walk): a drawn creature is stepped by its controller's
    /// update in the client pass (`CCCreature::UpdateMovement` 0x006BB890), which begins its stop by the stop clip's
    /// travel (`FollowPath` 0x00A64350) and plays the clip scaled to the distance left (`EnterStop` 0x00A6AD50); the
    /// clip's root motion carries it into its band, where the move update ends the walk (`WithinBand` at 0x007A964C).
    /// The move is still under way in that step and ends with success at the next.
    #[test]
    fn a_drawn_walk_is_carried_into_its_band_by_its_stop_clip_and_ends_with_success_at_the_next_step() {
        let (mut s, c) = drawn_walker();
        move_to(&mut s, c, GOAL);
        for _ in 0..MOST_FRAMES {
            s.frame(FRAME_MS);
            if s.w.finished(c) {
                break;
            }
        }
        assert_eq!(s.current(c), MOVE_TO_LOCATION, "arrived, the command not yet ended");
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
        let stops = &s.clips[&c].stops;
        let [distance] = stops[..] else {
            panic!("one stop clip: {stops:?}");
        };
        assert!(
            distance > 0.0 && distance <= STOP_TRAVEL,
            "begun within its travel of the end: {distance}"
        );
        assert!(complete_events(&mut s, c).is_empty());
        s.frame(FRAME_MS);
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION));
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    }

    /// A drawn creature's stop outlasts its move: the shared end's `RequestStop` (0x00A63AC0, from `Commands::EndShared`
    /// 0x00746900) leaves the stopping state 3 as it is, and the controller's update ends it only once its anim controller
    /// plays no start, stop or turn (`MovementController::Update` 0x00A644E0 at 0x00A64589). So the move ends with success
    /// while the stop clip's settle plays, the creature stands stopping, and it goes idle when the clip has run out; a
    /// creature not drawn is idle in the update its path ends in (the byte +0x74 tested first, 0x00A64580).
    #[test]
    fn a_drawn_creatures_stop_outlasts_its_move_and_ends_when_its_stop_clip_has_run_out() {
        /// The frames the stop clip plays.
        const CLIP_FRAMES: usize = (STOP_LENGTH_MS as f32 / FRAME_MS) as usize;
        let (mut s, c) = drawn_walker();
        move_to(&mut s, c, GOAL);
        until_over(&mut s, c);
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
        assert_eq!(
            s.bodies[&c].controller.motion,
            Motion::Stopping,
            "the settle still plays"
        );
        let mut frames = 0;
        while s.bodies[&c].controller.motion == Motion::Stopping {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames <= CLIP_FRAMES, "the stop never ended");
        }
        assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
        assert!(s.bodies[&c].controller.anim.held().is_none());

        let (mut s, c) = walker();
        s.hide(c);
        move_to(&mut s, c, GOAL);
        until_over(&mut s, c);
        assert_eq!(s.bodies[&c].controller.motion, Motion::Idle, "not drawn");
    }

    /// The drawn twin of the standing count (0x007A9130, 0x007A97DA to 0x007A9830): a drawn walker that moves under 2 cm
    /// an update for more than two seconds of updates, out of combat, fails its move with COMMAND_FAILED_INVALID_PATH,
    /// and the failed move's end drops its walk (`MoveToLocationEnd` 0x00746D60, `CCCreature::DropWalk` 0x006A2A20): the
    /// controller idle with no stop clip played.
    #[test]
    fn a_drawn_walker_that_stands_for_two_seconds_fails_with_invalid_path_and_drops_its_walk() {
        /// An AI level above 1, at which the count runs (0x007A97DA).
        const COUNTED_LEVEL: i32 = 3;
        /// The frames two seconds of standing take.
        const TWO_SECONDS: usize = (2000.0 / FRAME_MS) as usize;
        let (mut s, c) = drawn_walker();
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
        s.frame(FRAME_MS);
        let w = &s.bodies[&c].controller;
        assert!(w.path.is_empty());
        assert_eq!(w.motion, Motion::Idle);
        assert!(s.clips[&c].stops.is_empty(), "no stop clip");
    }

    /// A move a script clears drops its walk before the shared end asks the stop (`Commands::MoveToLocationEnd`
    /// 0x00746D60 calls `CCCreature::DropWalk` 0x006A2A20 for any result but success, then `EndShared` 0x00746900, whose
    /// `RequestStop` 0x00A63AC0 finds the state 0 and asks nothing): a drawn walker whose move is cleared mid-way stands
    /// where the clear found it, idle, and plays no stop clip.
    #[test]
    fn a_drawn_walk_cleared_mid_way_stops_where_it_is_with_no_stop_clip() {
        /// How far the walker is on its way when its move is cleared, metres.
        const ON_ITS_WAY: f32 = 1.5;
        let (mut s, c) = drawn_walker();
        move_to(&mut s, c, GOAL);
        while away(&s, c, START) < ON_ITS_WAY {
            s.frame(FRAME_MS);
        }
        let there = s.w.get(c).unwrap().position;
        s.clear(c, true);
        s.frames(3);
        assert_eq!(s.previous(c), MOVE_TO_LOCATION);
        assert_eq!(away(&s, c, there), 0.0, "it stands where the clear found it");
        assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
        assert!(s.clips[&c].stops.is_empty(), "no stop clip");
    }

    /// The drawn twin of the deactivation at a move's end (commands' property 9: `MoveToLocationEnd` 0x00746D60 reads
    /// the byte +0x421 before the shared end and deactivates the owner after it): a drawn creature's move queued with its
    /// deactivate flag leaves it inactive once it has arrived and ended, with the stop clip's settle still to play.
    #[test]
    fn a_drawn_move_with_its_deactivate_flag_leaves_its_owner_inactive_once_it_has_arrived() {
        for (deactivate, active_after) in [(true, false), (false, true)] {
            let (mut s, c) = drawn_walker();
            move_to(&mut s, c, GOAL);
            s.w.get_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, deactivate);
            until_over(&mut s, c);
            assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
            assert_eq!(s.w.get(c).unwrap().active, active_after, "deactivate {deactivate}");
            assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
        }
    }

    /// `AddCommand(OBJECT_SELF, CommandWait(1.0))`, then `SetLocalInt(OBJECT_SELF, "held", GetCommandQueueSize(OBJECT_SELF))`:
    /// what a COMMAND_COMPLETE handler of the property 9 tests does.
    fn queue_a_wait_and_count_the_queue() -> Vec<Op> {
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(1.0)),
            Op::Action {
                command: COMMAND_WAIT,
                args: 1,
            },
            Op::SelfObject,
            Op::Action {
                command: ADD_COMMAND,
                args: 5,
            },
            Op::MovSp(-4),
            Op::SelfObject,
            Op::Action {
                command: GET_COMMAND_QUEUE_SIZE,
                args: 1,
            },
            Op::Const(Value::String("held".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]
    }

    /// Commands' property 9, the order of an immediate end (`CCObject::StepCommands` 0x0073D320 ends the command with the
    /// immediate word 1, so `SendCommandComplete` 0x00743DD0 runs COMMAND_COMPLETE at once, 0x00743EFA;
    /// `MoveToLocationEnd` 0x00746D60 reads the byte +0x421 before `EndShared` 0x00746900 and calls the owner's slot
    /// +0x140 with 0 after it, whose `ClearAllCommands(1, 1)` drops what is queued): a drawn creature's move with its
    /// deactivate flag, ending with success at the step's head or failing in the step, runs its owner's COMMAND_COMPLETE
    /// handler before the deactivation: the Wait the handler queues is in the queue as it runs, and the deactivation
    /// after drops it, leaving the owner inactive with nothing under way or queued. (`GetObjectActive` cannot show the
    /// order: `CCObject::IsActive` 0x00699FA0 answers false while the deactivation is pending, from the move's start on.)
    #[test]
    fn a_moves_immediate_end_runs_its_handler_before_it_deactivates_the_owner() {
        /// An AI level above 1, at which the standing count runs (0x007A97DA).
        const COUNTED_LEVEL: i32 = 3;
        for fails in [false, true] {
            let (mut s, c) = drawn_walker();
            s.listen(c, on(COMMAND_COMPLETE, queue_a_wait_and_count_the_queue()));
            if fails {
                s.bodies.get_mut(&c).unwrap().controller.walk_speed = 0.0;
            }
            move_to(&mut s, c, GOAL);
            s.w.get_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, true);
            let mut frames = 0;
            while s.ran(c, COMMAND_COMPLETE) == 0 {
                s.w.get_mut(c).unwrap().state.insert("ai_level", COUNTED_LEVEL);
                s.frame(FRAME_MS);
                frames += 1;
                assert!(frames < MOST_FRAMES, "the move never ended");
            }
            let status = if fails { INVALID_PATH } else { SUCCESSFUL };
            assert_eq!(
                (s.seen(c, "i0"), s.seen(c, "i1")),
                (MOVE_TO_LOCATION, status),
                "fails {fails}"
            );
            assert_eq!(
                s.seen(c, "held"),
                1,
                "its Wait queued as the handler ran, fails {fails}"
            );
            assert_eq!(s.seen(c, "prev"), MOVE_TO_LOCATION);
            assert!(!s.w.get(c).unwrap().active, "inactive after it, fails {fails}");
            assert_eq!(
                (s.current(c), s.waiting(c)),
                (0, vec![]),
                "the Wait dropped, fails {fails}"
            );
        }
    }
}
