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
//! the search still answering, a creature in the way, the path made longer, the walk part
//! (the move target, the step of a creature not drawn, who is in the way, a conversation's space kept), and the walk's
//! end in its band or at its path's end, a walker that stood too long failing.
//!
//! In the exe: `CSSubActionHandler::MoveToLocation` 0x007A99B0 and the move update 0x007A9130 it calls with the
//! parameter 7, as the approaches (`ApproachRanged` 0x007AA200, `ApproachMelee` 0x007AA560) and the walk through places
//! (`MoveToMultiLocations` 0x007A9BD0, 7 and its look-ahead's 9: [`super::move_to_points`]) call it.

use crate::ai::ai_level;
use crate::ai::drive;
use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::in_way::Verdict;
use crate::ai::multi_move::{MOVE_WALK, WALK_PART};
use crate::ai::strafe;
use crate::game::approach;
use crate::game::approach::TIMEOUT;
use crate::game::carry_out;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::step::turn::Turning;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Search, Searching, Sight, Walk, Walked, Walking, grow_path, step_search};
use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::combat::modal;
use crate::game::commands::CommandData;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::Subaction;
use crate::game::commands::queue;
use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::scene;

/// The speed (m/s) under which a walk whose path is walked counts as stopped: its command ends once the controller has
/// come to rest from its stop, not while it still slides.
const STOPPED_SPEED: f32 = 0.01;

/// script.ldf's `COMMAND_FAILED_INVALID_PATH`: the move update's standing count fails the walk with it
/// (0x007A9812-0x007A9830, [`crate::game::combat::melee_ring::Stall`]).
pub(in crate::game::carry_out) const INVALID_PATH: i32 = -4;

/// The index of sub-action 14's weapon-state mode in its data (`SetInteger(2, ..)` at 0x00745707).
const MODE_INT: usize = 2;

/// The index of the walks' sight flag in their data (flag 7, `SetFlag(7, ..)` in `UseAbilityStart` 0x00743F50 and
/// `AttackStart` 0x00742FD0).
pub(super) const SIGHT_FLAG: usize = 7;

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
    /// Flag 7: the walk ends in its band only seeing its place ([`crate::game::carry_out::walk::Sight::Point`]), as a
    /// use of a ranged ability at the ground asks it (`UseAbilityStart` 0x00743F50).
    pub sight: bool,
    pub walk: Walk,
}

impl MoveToLocation {
    /// A walk of `range` to `place` (none for the command's own), its first run not yet made.
    pub fn new(place: Option<Vec3>, range: (f32, f32), mode: i32) -> Self {
        Self {
            place,
            range,
            mode,
            sight: false,
            walk: Walk::default(),
        }
    }

    /// Part of `SubAction::Write` (0x00743C70). Update this walk's slots, preserving unrelated command data.
    pub(in crate::game::carry_out) fn encode_location(&self, data: &mut crate::game::data_arrays::DataArrays) {
        data.set_int(MODE_INT, self.mode);
        data.set_float(0, self.range.0);
        data.set_float(1, self.range.1);
        if let Some(place) = self.place {
            data.set_vector(0, place);
        }
        data.set_flag(SIGHT_FLAG, i32::from(self.sight));
    }

    /// The walk a save's record holds, to be set up again from where its creature stands.
    pub(in crate::game::carry_out) fn read(record: &Subaction) -> Self {
        let float = |i: usize| record.data.floats().get(i).copied().unwrap_or(0.0);
        Self {
            sight: record.data.is_flag_set(SIGHT_FLAG),
            ..Self::new(
                record.data.vectors().first().copied(),
                (float(0), float(1)),
                record.data.ints().get(MODE_INT).copied().unwrap_or(0),
            )
        }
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
    let delay = command.int(crate::game::party::follow::MOVE_DELAY);
    let range = (
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let mode = drive::creature_movement_mode(world, object);
    let facing = command.location().map_or(Vec3::ZERO, |l| l.vector());
    vec![
        Entry::wait(delay),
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
    retarget(cx, step);
    let walked = move_update(cx, host, &mut step.walk, Walking::ToGoal, MOVE_WALK);
    answer(cx, walked)
}

/// MoveToLocation and both approaches filter every continuing move, including the first
/// search and pending path requests (0x007A947B, 0x007A9894). A successful arrival or a
/// failure keeps its own result. MoveToMultiLocations filters each leg in Through::update.
pub(super) fn answer(cx: &StepCx<'_, '_>, walked: Walked) -> Answer {
    match walked {
        Walked::GoingOn => match queue::filter_move_result(cx.game.world, cx.game.tables, cx.object, 0) {
            0 => Answer::GoingOn,
            status => Answer::Failed(status),
        },
        Walked::Arrived => Answer::Done,
        Walked::Failed(status) => Answer::Failed(status),
        Walked::NoPath | Walked::Barred(_) => Answer::Failed(cx.game.world.no_path_status(cx.object)),
    }
}

/// Sub-action 14's first run (flag 0 clear, 0x007A99B0) up to the move update: vector 0, the place, is put on the
/// ground (`CCArea::GroundHeight` 0x00685430 at 0x007A9A6C) and written to vectors 0 and 1; floats 0 and 1 are clamped
/// (`ClampRangeFloats` 0x007A2270 at 0x007A9A94). A creature already in their band about the place (`WithinBand`
/// 0x007A3090 at 0x007A9B53), and with flag 7 seeing it (`Combat::LineOfSightToPoint` 0x0067C700 at 0x007A9B1B: a use of
/// a ranged ability at the ground), answers 1 (0x007A9B66) with nothing else done. Else the weapon state is set from int 2
/// over the legs (`SetWeaponState(creature, int 2, 1)` at 0x007A9B7E) and the search is asked: its first call switches
/// off the auto-cancel modes (0x007A9B96), chooses the goal (`SetApproachGoal` 0x007A6CA0 at 0x007A9BA4), sets float 2
/// to float 0 less float 1 (0x007A9AEC) and runs the move update (0x007A9BB9), as every later run does alone (the JNZ
/// at 0x007A9A10). A move to a location's first run takes the command's flag 3, a retarget given while its delay ran:
/// its own search is that retarget's (0x007A6D82, 0x007A9307).
///
/// Left out: the -3 for a null creature, sub-action or data (0x007A99DA) and for a creature in no area (0x007A9A03),
/// which no start passes (each adds sub-action 14 for a creature it has, with data it made) and no command's step meets
/// (it runs for the creatures of the world's areas); and vector 2, the standing count's last place (0x007A9A3D), which
/// the move update's search block places itself ([`step_search`]).
fn first_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut MoveToLocation) -> Answer {
    let object = cx.object;
    step.walk.begun = true;
    let place = step.place.or_else(|| cx.current()?.vectors.first().copied());
    let Some(place) = place else {
        return Answer::Failed(carry_out::no_target_status(MOVE_TO_LOCATION));
    };
    let place = place
        .xy()
        .extend(cx.game.tables.ground_height(place).unwrap_or(place.z));
    let (most, least) = approach::clamp_range(step.range.0, step.range.1);
    step.walk.sight = step.sight.then_some(Sight::Point(place));
    if melee_ring::within_band(host.here().xy(), place.xy(), most, least)
        && step.walk.sight.is_none_or(|sight| sight.seen(cx.game, object, host).0)
    {
        return arrived(cx, host, &mut step.walk);
    }
    host.set_weapon_state(cx.game.world, object, step.mode);
    let walked = begin_walk(cx, host, &mut step.walk, Walking::ToGoal, place, (most, least));
    answer(cx, walked)
}

/// The first run cancels auto modes (0x007A9B96, 0x007AA4AB, 0x007AA786) then runs the full
/// MoveUpdate. A direct path can already be in band, so check arrival before FilterMoveResult
/// decides whether Hold Position forbids the approach (0x007A964C, 0x007A9894).
pub(super) fn begin_walk<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
    goal: Vec3,
    range: (f32, f32),
) -> Walked {
    modal::cancel_auto_modals(cx.game, cx.object);
    walk.searching = Some(Searching::new(Search::First, goal, range));
    move_update(cx, host, walk, walking, MOVE_WALK)
}

/// Queue a replacement search even when the original path is still pending.
/// MoveUpdate handles waiting, requesting the path and walking it in one pass.
/// A direct path reaches the blocker and arrival checks immediately (0x007A93D5).
fn retarget(cx: &StepCx<'_, '_>, step: &mut MoveToLocation) {
    use crate::game::commands::FLAG_REGOAL;
    if let Some(c) = cx.current()
        && c.kind == MOVE_TO_LOCATION
        && c.flag(FLAG_REGOAL)
        && let Some(&to) = c.vectors.first()
    {
        // Float 2 was set at first setup (0x007A9AEC), even if no path has arrived yet.
        let range = step.walk.searching.as_ref().map_or(step.range, |search| search.range);
        step.walk.searching = Some(Searching::new(Search::Retarget, to, range));
    }
}

/// Only the approaches check the countdown, on later runs before MoveUpdate (0x007AA546 and 0x007AAA25).
/// A walk to a location or through places neither checks nor resets a previous approach's timer.
pub(super) fn approach_update<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
    timeout: Option<f32>,
) -> Walked {
    if cx
        .game
        .world
        .creature_mut(cx.object)
        .is_some_and(|c| c.timers.approach.timed_out(timeout))
    {
        fail_walk(cx, host, "times out");
        return Walked::Failed(TIMEOUT);
    }
    move_update(cx, host, walk, walking, MOVE_WALK)
}

/// `CSSubActionHandler::MoveUpdate` (0x007A9130) of a walk under way over the path its controller holds, as every
/// walking sub-action runs it after its own tests (14, `MoveToLocation`; 15, `ApproachRanged`; 4, `ApproachMelee`, for
/// a move, a use, an attack and a use of an ability alike; 52, `MoveToMultiLocations`, on the path slot it makes
/// current): its search while one is under way ([`step_search`]); the creature in its way; the re-path;
/// the path still growing; with the parameter `flags`' bit 2 ([`WALK_PART`]) the walk part, then the band (with flag
/// 7's sight, [`Walk::ends_in_band`]) or the path's end and the standing count (bit 4's, which every caller passes with
/// bit 2: 7). Bit 8, the search's start from vector 4, is its [`Searching::from`]. Arrived when its path is walked and
/// the creature has stopped.
pub(super) fn move_update<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
    flags: u32,
) -> Walked {
    let (object, now) = (cx.object, cx.now);
    // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
    // `crate::ai::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head (0x007A9190):
    // nothing searched, nothing walks, no standing is counted, no arrival.
    let blocked = host.parts().0.blocked;
    if matches!(blocked, Blocked::Waiting(_)) {
        // A waiting first run must redo setup once the way clears (0x007A9190).
        if walk
            .searching
            .as_ref()
            .is_some_and(|s| s.kind == Search::First && s.calls == 0)
        {
            walk.searching = None;
            walk.begun = false;
        }
        return Walked::GoingOn;
    }
    // State 2 requests a new path to the same goal and keeps the standing count (0x007A9240).
    if blocked == Blocked::Repath
        && walk.searching.is_none()
        && let Some(goal) = walk.goal.or_else(|| host.parts().1.path.last().copied())
    {
        host.say(format!("{now:.2} s: object {object} searches its way again"));
        walk.searching = Some(Searching::new(Search::Repath, goal, (0.0, 0.0)));
    }
    // A 4 waits for another call. As soon as a path comes back, even after a 4, walk it in this update
    // (0x007A935F to 0x007A93D5). A door opened between calls is open to that search (#259, #263).
    if walk.searching.is_some() {
        let walked = step_search(cx, host, walk, walking);
        if walked != Walked::GoingOn || walk.searching.is_some() {
            return walked;
        }
    } else if let Some(walked) = grow_path(cx, host, walk) {
        return walked;
    }
    // The walk part, with bit 2 alone (0x007A93D5), sets flag 0: the look-ahead's search (9) neither walks nor ends.
    if flags & WALK_PART == 0 {
        return Walked::GoingOn;
    }
    walk.begun = true;
    let met_controlled = walk_part(cx, host, walk.goal);
    let here = standing_at(cx, host);
    // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update
    // each frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1,
    // 0x007A9770): not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before
    // the update on the later runs of ApproachMelee.
    if walk.ends_in_band(cx, host, here) {
        cx.stop_movement(host.controller_mut(), true);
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
fn walk_part<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk_goal: Option<Vec3>) -> bool {
    let object = cx.object;
    let was = standing_at(cx, host);
    take_move_target(cx, host, walk_goal, was);
    let combat_speed = host.combat_speed(cx.game.world);
    host.controller_mut()
        .step_undrawn(cx.game, object, cx.update_ms, combat_speed);
    let here = standing_at(cx, host);
    let met_controlled = in_the_way(cx, host, here);
    // The move update's walk part then keeps the walker out of a conversation's space (`KeepWalkerOutOfConversation`
    // 0x007A3B90, called at 0x007A961A after the in-the-way reaction): in the dialogue mode only, a walker outside the
    // box whose point two personal spaces ahead (`CCCreature::PersonalSpace` 0x006A21A0, slot 0x9C) is inside it is
    // held, state 4 with a timer of 0x7FFFFFFF, and listed for the mode's leave.
    let w = host.parts().1;
    if cx.game.world.game_mode_controller().mode() == crate::gui::GameMode::Dialog && w.path.get(w.next).is_some() {
        let appearance = cx.game.world.model_state(object).map_or(0, |o| o.appearance);
        let space = reach::per_space_of(cx.game.tables, appearance);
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

/// ApproachRanged and ApproachMelee return failures directly (0x007AA28F, 0x007AA5DC).
/// The command's end decides whether to drop the walk before EndShared requests a stop.
pub(super) fn fail_walk<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, line: &str) {
    let (object, now) = (cx.object, cx.now);
    host.say(format!("{now:.2} s: object {object} {line}"));
}

/// A walk ended in its band, at its path's end or on the controlled creature: the step is done, and what follows it on
/// the list (a move's turn, a use, a talk) runs with the time the walk left. The move update asks no more of the body
/// than its controller's stop (`MoveUpdate` 0x007A9130, `StopMovement(true)` at 0x007A9770); the anim controller's own
/// update enters the stop clip or the pause (`SetMode` 0x00A6BC40: a stop with no clip goes to its idle through
/// `EndTransition` 0x00A6BF70 and `OnEnterIdleMode` 0x00A6B6C0).
fn arrived_walk<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Walked {
    walk.moving = false;
    walk.band = None;
    let (object, now) = (cx.object, cx.now);
    announce(host, format!("{now:.2} s: object {object} arrives"));
    Walked::Arrived
}

/// A walk whose first run found its creature within its band already: done, as a walk that arrived.
pub(super) fn arrived<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Answer {
    arrived_walk(cx, host, walk);
    Answer::Done
}

/// The walk part's move target, before the controller's frame is made (0x007A93F6 to 0x007A9488, ahead of the frame at
/// 0x007A9494): the attack target where it is within the approach range of the move's goal
/// (`IsWithinCombatApproachRange` with the goal, the facing not checked, then `SetMoveTarget` 0x007A3400 at
/// 0x007A9430), else none (`ClearMoveTarget` 0x00742D30). A walk whose data has flag 2 set (a use's) is not asked and
/// clears it (`JNZ 0x007a9482`). So the step a creature not drawn takes in this run already faces the target it took.
fn take_move_target<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk_goal: Option<Vec3>, here: Vec3) {
    let object = cx.object;
    let no_move_target = cx
        .game
        .world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(crate::ai::strafe::walk_takes_no_move_target);
    if no_move_target {
        if host.parts().1.move_target.is_some() {
            host.controller_mut().clear_move_target();
        }
        return;
    }
    let w = host.parts().1;
    let goal = walk_goal.or_else(|| w.path.last().copied()).unwrap_or(here);
    let target = strafe::within_approach_range(
        cx.game.world,
        cx.game.tables,
        object,
        goal,
        false,
        w.move_target.is_some(),
    );
    if w.move_target != target {
        host.controller_mut().take_move_target(target);
    }
}

/// Where the creature is for the move update: a creature drawn where its body is drawn; one not drawn where the world
/// has it, its own step having put it there (`MovementController::step_undrawn`).
pub(super) fn standing_at<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>) -> Vec3 {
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
        Some(&mut blocked),
        &|w, o| approach::is_in_combat(w, o),
        // The rooms' visibility (the candidates' room mask, as perception's; every room without a ground).
        &|w, a, b| host.views(w, a, b),
    );
    if host.parts().0.blocked != blocked {
        host.carrying_mut().blocked = blocked;
    }
    let met = verdict == Verdict::Done;
    if met {
        cx.stop_movement(host.controller_mut(), true);
    }
    match verdict {
        Verdict::Done => host.say(format!("{now:.2} s: object {object} met the controlled creature")),
        Verdict::Blocked => host.say(format!("{now:.2} s: object {object} blocked: {blocked:?}")),
        _ => {}
    }
    met
}

/// A walk not in its band: standing too long fails it. None where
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
        // The standing failure asks for a stop (0x007A9894). DropWalk belongs to the command end,
        // which a walk through places need not reach at an intermediate waypoint.
        cx.stop_movement(host.controller_mut(), true);
        announce(host, format!("{} s: object {object} stood too long", cx.now));
        return Some(Walked::Failed(INVALID_PATH));
    }
    let w = host.parts().1;
    if walk.band.is_some() || walking || w.speed > STOPPED_SPEED || w.turning.is_some() {
        return Some(Walked::GoingOn);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::{Grid, WalkGrid};
    use crate::game::carry_out::tests::Bare;
    use crate::game::combat::combat_data::CombatState;
    use crate::math::Vec2;
    use crate::world::state::object::ObjectType;

    fn open_grid() -> WalkGrid {
        WalkGrid::new(Grid {
            columns: 20,
            rows: 20,
            cell_size: 0.5,
            base: Vec2::new(-5.0, -5.0),
            padding: 0.25,
            cells: vec![0; 400],
            heights: vec![0; 400],
            levels: vec![crate::ai::pathfinding::contract_support::whole(20)],
            ..Grid::default()
        })
    }

    /// `MoveUpdate` (0x007A9130:3300-3305) sets/clears `move_target` without checking `host.strafes()`, and tests
    /// `walk.goal` rather than `path.last()`.
    #[test]
    fn take_move_target_runs_without_strafes_and_uses_walk_goal() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(1.0, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        w.set_dead_for_test(foe, false);
        w.creature_data_mut(c).combat.set_state(CombatState::InCombat);
        w.creature_data_mut(c).combat.set_attack_target(Some(foe));

        // `host.strafes` is false and `path.last()` is far out of combat approach range, while `walk.goal` is close.
        let mut host = Bare::default();
        assert!(!host.strafes);
        host.controller.path = vec![Vec3::ZERO, Vec3::new(40.0, 0.0, 0.0)];

        let mut f = crate::scripting::delivery::functions(&mut w);
        let cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: c,
            now: 0.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        take_move_target(&cx, &mut host, Some(Vec3::new(1.5, 0.0, 0.0)), Vec3::ZERO);
        assert_eq!(host.controller.move_target, Some(foe));

        // Moving `walk.goal` out of approach range clears `move_target` even when `strafes` is false.
        take_move_target(&cx, &mut host, Some(Vec3::new(40.0, 0.0, 0.0)), Vec3::ZERO);
        assert_eq!(host.controller.move_target, None);
    }

    /// When `Blocked::Repath` resolves a path synchronously in `MoveUpdate`, execution falls through to the walk part
    /// and band arrival in the same update (0x007A9130).
    #[test]
    fn blocked_repath_with_synchronous_path_falls_through_to_walk_part() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        crate::test_support::give_walk_grid(&mut w, c, open_grid());

        let mut host = Bare::default();
        host.carrying.blocked = Blocked::Repath;
        let mut walk = Walk {
            goal: Some(Vec3::new(1.0, 0.0, 0.0)),
            band: Some(approach::Band::ranged(Vec2::new(1.0, 0.0), 2.0, 0.0)),
            ..Walk::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: c,
            now: 0.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        // Creature at origin is already within band 2.0 of goal (1, 0, 0): synchronous repath falls through to arrive.
        let walked = move_update(&mut cx, &mut host, &mut walk, Walking::ToGoal, MOVE_WALK);
        assert_eq!(walked, Walked::Arrived);
        assert!(walk.begun);
    }
}
