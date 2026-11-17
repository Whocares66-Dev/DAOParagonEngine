//! The creature's current command carried out in its update: `CCObject::StepCommands` (0x0073D320, the last call of
//! `CCCreature::Update` 0x006BE4B0), whose head has ended a finished success (`crate::scripting::events::end_finished_command`, in the world pass)
//! and which runs the sub-action under way or, with none, begins the next command (`StartNextCommand`, each command's
//! `Commands::*Start`). The sub-actions run here are the walks and their move update (`CSSubActionHandler::MoveUpdate`
//! 0x007A9130), the turns (`TurnToward` 0x007A51F0), the talk (12), the use (21), the jump (32, 33), the flight (47), the walk
//! through places (52), the wait (36) and the animation's steps (37); an attack's and an interaction's animation are the
//! host's carriers ([`Outcome`]), as are the clips each plays.
//!
//! What the command asks of the creature's body (its clips, its root motion, its drawn place) and of the level (the use
//! spot's and the jump's searches, the rays) it asks of its [`CommandHost`]; the app answers with Bevy's players and the
//! install. The state the sub-actions keep is the creature's [`Carrying`].

use super::carrying::{Carrying, Follow, StartAt, Using};
use super::search::{Searching, Then, grow_path, step_search, use_spot_floor};
use super::{Fly, FlyClip, Resume, TalkApproach};
use crate::ai::in_way::{self, Blocked, Verdict};
use crate::ai::move_update::{PathContext, mover_of};
use crate::ai::movement::Motion;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::multi_move::{MultiMoveWalker, Points, deliver_reached, first_goals};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::approach::{self, Approach, Band, TIMEOUT};
use crate::game::combat::attack::SightRay;
use crate::game::combat::attack::TurnRun;
use crate::game::commands::ATTACK;
use crate::game::commands::CommandData;
use crate::game::commands::FLY;
use crate::game::commands::INTERACT;
use crate::game::commands::JUMP_TO_LOCATION;
use crate::game::commands::JUMP_TO_OBJECT;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::MOVE_TO_OBJECT;
use crate::game::commands::MOVE_TO_POINTS;
use crate::game::commands::PLAY_ANIMATION;
use crate::game::commands::SHEATHING;
use crate::game::commands::START_CONVERSATION;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::SWITCH_WEAPON_SETS;
use crate::game::commands::TURN;
use crate::game::commands::USE_ABILITY;
use crate::game::commands::USE_OBJECT;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::interact::{self, AfterWalk};
use crate::game::performing::{run_flag, runs};
use crate::game::sync::Placement;
use crate::math::{Vec2, Vec3};
use crate::scripting::functions::Functions;
use crate::world::World;
use crate::world::placement::SafeProbe;
use crate::world::state::object::Object;

/// A move to an object's or a talk's flag 13: a dead target is valid (`ApproachTargetValid` 0x007A59C0).
const FLAG_ALLOW_DEAD: usize = 13;

/// The speed (m/s) under which a walk whose path is walked counts as stopped: its command ends once the controller has come
/// to rest from its stop, not while it still slides.
const STOPPED_SPEED: f32 = 0.01;

/// script.ldf's `COMMAND_FAILED_INVALID_PATH`: the move update's standing count fails the walk with it (0x007A9812-0x007A9830,
/// [`crate::game::combat::melee_ring::Stall`]).
const INVALID_PATH: i32 = -4;

/// `CommandSwitchWeaponSets`'s set when its int 0 is missing: the set after the active one (`ForScript_SwitchWeaponSet`'s -1).
const NEXT_WEAPON_SET: i32 = -1;

/// Sub-action 48's int 0 that draws (0 sheathes, any other toggles: [`crate::game::performing::sheathing_drawn`]), as
/// `Commands::SwitchWeaponSetsStart` sets it (`PUSH 0x1` at 0x00743631).
const DRAW: i32 = 1;

/// What the creature's update hands the command step: the scripts' functions over the world (with the install's data and
/// scripts), the area's path context and walk grid, the creature, the creatures' clock (seconds), the frame's milliseconds
/// and the creature's own.
pub struct StepCx<'a, 'f> {
    pub f: &'a mut Functions<'f>,
    pub ctx: PathContext<'a>,
    pub grid: Option<&'a mut WalkGrid>,
    pub object: u32,
    pub now: f32,
    pub frame_ms: f32,
    /// The milliseconds since the creature's last update (ObjectTimer +8, 0x006FA1D0: [`World::update_ms`]).
    pub update_ms: f32,
}

/// How the step ended: done, or the command's own carrier is to run now (the host's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// An attack under way or begun this step ([`Carrying::attack`]): its carrier runs (`crate::game::swing::AttackState::carry_out`).
    Attack,
    /// An interaction's sync animation under way (sub-action 53, 0x007A6EA0): its step plays the phases' clips.
    Interact,
}

/// What a command's step asks of the creature's body and the level about it: the app's answer with Bevy's players, the
/// install and the physics scene.
pub trait CommandHost<N> {
    /// The command's state and the creature's movement controller, apart.
    fn parts(&mut self) -> (&mut Carrying, &mut MovementController<N>);
    /// Where the creature is drawn.
    fn here(&self) -> Vec3;
    /// The way its drawing faces (its turn's y axis).
    fn forward(&self) -> Vec3;
    /// Whether it gives a deathblow or stands in an effect's pose: nothing else is done until that ends.
    fn posed(&self) -> bool;
    /// Whether it has the combat movement tree's strafe leaves: only such a one takes a move target.
    fn strafes(&self) -> bool;
    /// `HasAnimation` (0x00694E70): a node of the creature's trees for the row.
    fn has_clip(&self, row: i32) -> bool;
    /// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them; none where the creature has no clip for the row.
    fn fly_clip(&self, row: i32) -> Option<FlyClip>;
    /// `CCCreature::AnimationStepLength` (0x006957A0) of the row, seconds.
    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// What is left of the stop clip's travel (`MovementController::StopClipTravelLeft` 0x00A636B0).
    fn stop_left(&self, world: &World, object: u32) -> f32;
    /// The placeable's use spot (`CCPlaceable::GetUseSpot` 0x0074F240) for a user at `user` of that personal space and eye
    /// height; `retry` its 5th argument; `probe` the user's, for IsLocationSafe's ray in its GetSafeLocation calls. None where
    /// its melee ring has no room.
    fn use_spot(
        &self,
        grid: &WalkGrid,
        target: &Object,
        user: Vec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
        probe: &SafeProbe,
    ) -> Option<Vec2>;
    /// `CCArea::GetSafeLocation` (0x0073E370) about `at` within `reach`, `reachable` its flag, for the jumps.
    fn jump_spot(&self, grid: &WalkGrid, at: Vec3, reach: f32, reachable: bool, probe: &SafeProbe) -> Option<Vec3>;
    /// `Combat::LineOfSight` (0x0067C750) along `ray`, `target` ignored; clear where the level has no collision.
    fn sees(&self, ray: Option<SightRay>, target: u32) -> bool;
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    fn views(&self, world: &World, a: u32, b: u32) -> bool;

    /// The pause played, looping, at the commands' blend.
    fn play_pause(&mut self);
    /// The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
    fn enter_idle(&mut self);
    /// A move's cycle where the controller is moving already (a move retargeted, a path found again).
    fn begin_move(&mut self);
    /// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set, as a walk's first run calls it with its int 2,
    /// `mode` ([`crate::game::performing::weapon_state_wanted`]: 0 nothing, 2 sheathes, any other draws): weapons not as asked
    /// are drawn or sheathed over the legs' clip, as asked only the combat trees follow.
    fn set_weapon_state(&mut self, world: &mut World, object: u32, mode: i32, now: f32);
    /// A cleared PlayAnimation's clip let run out (`Commands::PlayAnimationEnd` 0x00746E80 stops none).
    fn let_clip_run_out(&mut self);
    /// The row's clip played, looping, at the commands' blend, where the creature has one.
    fn play_looping(&mut self, row: i32);
    /// The PlayAnimation's next step (sub-action 37, 0x007A4390). Whether the command ended.
    fn step_animation(&mut self, world: &mut World, object: u32, now: f32) -> bool;
    /// The draw or sheathe (sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0) on `command`'s data: a Sheathing
    /// command's, its wait ([`sheathing_start`]) out, or a weapon switch's draw ([`switch_weapon_sets_start`]).
    fn sheathing(&mut self, world: &mut World, object: u32, command: &CommandData, now: f32);
    /// A flight's sub-action 37 on its first run: the clip played at the commands' blend, its root motion placed.
    fn fly_played(&mut self, row: i32, seconds: f32, placement: Placement);
    /// The flight clip's own event 0x23 turns the controller off when the clip reaches it (`CCCreature::OnAnimationEvent`
    /// 0x006C0BF0, case 0x23): at this time.
    fn controller_off_at(&mut self, at: f32);
    /// The ended commands' shared end (`Commands::EndShared` 0x00746900) on the body.
    fn end_commands(&mut self, world: &mut World, object: u32);
    /// The creature drawn at `position` (SetPosition), turned to `facing` where it is given.
    fn place(&mut self, position: Vec3, facing: Option<Vec3>);

    /// A line for the script trace.
    fn say(&mut self, line: String);
    /// A line for the log where the script trace is asked for.
    fn log(&mut self, line: &str);
    /// A line for the log.
    fn info(&mut self, line: &str);
    /// A line for the debug log.
    fn debug(&mut self, line: &str);
}

/// The script trace's line, and the log's where the trace is asked for.
fn announce<N>(host: &mut dyn CommandHost<N>, line: String) {
    host.log(&line);
    host.say(line);
}

/// The id of the creature's command under way.
fn current_id(world: &World, object: u32) -> Option<u64> {
    world.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id)
}

/// The exe's stop (`Commands::EndShared` 0x00746A0C: `RequestStop` 0x00A63AC0 unless the keys drive it, [`crate::game::end_shared`]),
/// its pause playing where it was already standing; a walker that was moving goes to state 3 and its stop clip hands back to
/// the pause.
pub(super) fn stand<N>(host: &mut dyn CommandHost<N>) {
    let w = host.parts().1;
    let driven = w.driven;
    w.stop_movement(!driven);
    if w.motion == Motion::Idle {
        host.play_pause();
    }
}

/// Sub-action 12's first step (`super::talk_waits`, Talk 0x007A3700): a target gone or dead fails the command (-1); else the
/// talk waits a step, and the next speaks ([`Carrying::talk_due`]).
pub(super) fn begin_talk(world: &mut World, carrying: &mut Carrying, target: u32, speaker: u32) {
    let mut started = false;
    match super::talk_waits(world, target, &mut started) {
        Ok(_) => carrying.talk_due = Some(target),
        Err(answer) => world.complete(speaker, answer),
    }
}

/// One run of `CSSubActionHandler::TurnToward` (0x007A51F0, [`crate::game::combat::attack::turn_toward_run`]) for a command's own turn from the
/// creature's `orientation` toward `way`.
fn turn_run(f: &mut Functions<'_>, object: u32, orientation: Vec3, way: Vec3) -> TurnRun {
    crate::game::combat::attack::turn_toward_run(f, object, way, orientation.to_angle())
}

/// The use itself, sub-action 21 (`CSSubActionHandler::UseObject` 0x007A78F0) on arrival: the target gone or dead (-3) or out
/// of the user's line of sight (-1, `Combat::LineOfSight`: the placeable branch's ray) fails the command at once
/// ([`super::use_check`]); a target that is not a placeable is done with no event; a body bag whose creature is still there
/// is filled (0x006B9620, [`crate::game::items::loot::fill_body_bag`]); then the command's action must be one the placeable's state offers (-1
/// else), is kept as its +0x68C, and EVENT_TYPE_USE (14) or the trap follows ([`super::use_object`]). A failure ends the
/// command here (its sub-action's answer, 0x0073D3C3), so the callers' success after it finds no command to end.
pub(super) fn use_placeable<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, target: u32) {
    let user = cx.object;
    let ray = crate::game::combat::attack::attack_sight_ray(cx.f, user, target);
    let sees = host.sees(ray, target);
    let answer = match super::use_check(cx.f.world, target, user, sees) {
        Err(failure) => failure,
        Ok(false) => SUCCESSFUL,
        Ok(true) => {
            crate::game::items::loot::fill_body_bag(cx.f, target);
            let action =
                cx.f.world
                    .get(user)
                    .and_then(|o| o.current.as_ref())
                    .filter(|c| c.kind == USE_OBJECT)
                    .and_then(|c| c.ints.first().copied())
                    .unwrap_or(0);
            super::use_object(cx.f.world, cx.f.data, target, user, action)
        }
    };
    let tag = cx.f.world.get(target).map_or("?", |o| o.tag.as_str()).to_owned();
    host.info(&format!("use {tag}: {answer}"));
    if answer != SUCCESSFUL {
        cx.f.world.complete(user, answer);
    }
}

/// A move's end with a failure: the walk dropped with no stop clip (the move's end, `MoveToLocationEnd` 0x00746D60), the
/// command completed with `status`, the pause played.
fn fail_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, line: &str) {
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

/// The creature's command step (`CCObject::StepCommands` 0x0073D320) at its turn in the world pass: the sub-action under way
/// run, or, with none, the next command begun.
pub fn step_commands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Outcome {
    let (object, now) = (cx.object, cx.now);
    // The step runs only for an active object (its byte +0x2C5, `CMP byte ptr [ESI + 0x2c5], 0x0 / JZ 0x0073d44f`): one made
    // inactive earlier in its own update (its heartbeat's SetObjectActive) neither runs its sub-action nor begins the next
    // command, as the head's end of a finished one (`World::take_finished`) does not.
    if !cx.f.world.get(object).is_some_and(|o| o.active) {
        return Outcome::Done;
    }
    // sf-creatures: the dead do nothing (their death is the host's).
    if cx.f.world.creature_dead(object) {
        return Outcome::Done;
    }
    // CCCreature::Update's commands' step (CCObject::StepCommands, its last call, 0x006BE4B0), run at the creature's turn,
    // which the world pass gives it.
    let update_ms = cx.update_ms;
    // In a deathblow's Cast, or an effect's pose: nothing else is done until it ends.
    if host.posed() {
        return Outcome::Done;
    }
    // Sub-action 12's second step (Talk 0x007A3700): the dialogue event, unless the scripts cleared the command since.
    if let Some(target) = host.parts().0.talk_due.take() {
        let talking =
            cx.f.world
                .get(object)
                .and_then(|o| o.current.as_ref())
                .filter(|c| c.kind == START_CONVERSATION)
                .cloned();
        if let Some(command) = talking {
            // RunEventScript at once on the target (0x007A37DA), as the dialogue's own deliveries run it, on the command's data.
            super::speak_to(cx.f, target, object, &command);
        }
        return Outcome::Done;
    }
    // S5: an attack under way goes on.
    if host.parts().0.attack.is_some() {
        return Outcome::Attack;
    }
    if let Some(outcome) = interaction(cx, host) {
        return outcome;
    }
    // A move or a timed command the scripts cleared (ClearAllCommands) stops where it is: its command gone, or an ability begun
    // in its place (the use's carrier's to carry out, not this).
    let current = cx.f.world.get(object).map(|o| o.current.as_ref().map(|c| c.kind));
    if current.is_some_and(|c| c.is_none_or(|k| k == USE_ABILITY)) {
        let drops = cx.f.world.walk_drops.contains(&object);
        let (c, w) = host.parts();
        if let Some(animating) = c.stop_cleared(w, drops) {
            // An ability in its place plays its own clips (its approach's walk or stand, then its conjure or cast), which may
            // have begun this frame already: a pause here would take the cast clip's place (Wynne's Arcane Bolt ordered over
            // her AI's Wait played Cast Direct end 290 and never Cast Direct 246).
            // A cleared PlayAnimation stops no clip (`Commands::PlayAnimationEnd` 0x00746E80): its clip runs out.
            if current == Some(None) && animating {
                host.let_clip_run_out();
            } else if current == Some(None) {
                host.play_pause();
            }
        }
    }
    // #34: a move whose start a group move put off (0x006ADF70's delay) sets off when it is due: sub-action 14's first run
    // ([`set_off`]), to where its command says then. A click's retarget meanwhile set flag 3, which the first run sets itself
    // and its move update's search takes (0x007A6D82, 0x007A9307): one search.
    if let Some(start) = host.parts().0.start_at {
        if now < start.due {
            return Outcome::Done;
        }
        host.parts().0.start_at = None;
        let command =
            cx.f.world
                .get_mut(object)
                .and_then(|o| o.current.as_mut())
                .filter(|c| c.kind == MOVE_TO_LOCATION)
                .map(|c| {
                    c.set_flag(crate::game::commands::FLAG_REGOAL, false);
                    c.clone()
                });
        if let Some(command) = command
            && let Some(place) = command.location.map(|l| l.position)
        {
            set_off(cx, host, &command, place, start.mode);
            return Outcome::Done;
        }
    }
    if let Some(outcome) = follow(cx, host) {
        return outcome;
    }
    if let Some(outcome) = use_walk(cx, host) {
        return outcome;
    }
    // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath once an
    // update, the search keeping its ends): neither walking nor counting the standing until it answers ([`step_search`]). A
    // door opened meanwhile (the use before it, whose USE the door's script answers at the next update's event pass) is open
    // to it (#259, #263).
    if host.parts().0.searching.is_some() {
        step_search(cx, host);
        return Outcome::Done;
    }
    if retarget(cx, host) {
        return Outcome::Done;
    }
    // Out of a move, no standing is counted: the next move's count starts from nothing.
    let c = host.parts().0;
    if !c.moving {
        c.stall = crate::game::combat::melee_ring::Stall::default();
        c.follow = None;
    }
    if host.parts().0.moving && walk(cx, host, update_ms) {
        return Outcome::Done;
    }
    if let Some(until) = host.parts().0.until {
        if now < until {
            return Outcome::Done;
        }
        let c = host.parts().0;
        c.until = None;
        if c.animation.is_some() {
            if !host.step_animation(cx.f.world, object, now) {
                return Outcome::Done;
            }
        } else if let Some(command) = sheathing_waited(cx.f.world, object) {
            host.sheathing(cx.f.world, object, &command, now);
            return Outcome::Done;
        } else {
            // A flight's sub-action 37 answers 1 at its step's end with no play call (0x007A4390, its int 4 0 and flag 4
            // unset): the clip goes on to what its clip set hands it to, no pause asked.
            let flight =
                cx.f.world
                    .get(object)
                    .and_then(|o| o.current.as_ref())
                    .is_some_and(|c| c.kind == FLY);
            cx.f.world.complete(object, SUCCESSFUL);
            announce(host, format!("{now:.2} s: object {object} completes its command"));
            if !flight {
                host.play_pause();
            }
        }
    }
    begin_next(cx, host, update_ms)
}

/// An interact command (type 37) under way ([`Carrying::interact`]): ended by the scripts' clearing it, or by a failure of its
/// walk, the end handler (0x007472E0) has run at the command's end ([`interact::interact_end`]: the controller on, the manual
/// placement ended with its snap to the ground); its animation is the host's to step; its walk or turn done, the next step.
/// None where the step goes on.
fn interaction<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let c = host.parts().0;
    let (command, playing, partner) = c.interact.as_ref().map(|st| (st.command, st.playing(), st.partner))?;
    let walking = c.moving || c.searching.is_some();
    let ours =
        cx.f.world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.kind == INTERACT && c.id == command);
    if !ours {
        host.parts().0.interact = None;
        let (c, w) = host.parts();
        c.moving = false;
        c.searching = None;
        c.goal = None;
        w.stop_movement(true);
        w.turning = None;
        if cx.f.world.get(object).is_some_and(|o| o.current.is_none()) {
            host.play_pause();
        }
        return None;
    }
    if playing {
        return Some(Outcome::Interact);
    }
    if walking {
        return None;
    }
    let goal = crate::game::combat::attack::turn_goal(cx.f, object, partner);
    let here = host.here();
    let (c, w) = host.parts();
    let st = c.interact.as_mut()?;
    // Debug: where the interaction's walk ended against its spot (the 0.25 m against vanilla's 0.15 m, #376).
    let line = (st.stage == interact::Stage::Walking).then_some(st.spot).flatten().map(|spot| {
        format!(
            "interaction walk ended: object {object} at {here:?}, spot {spot:?}, flat distance {:.3} m, path end {:?}",
            here.xy().distance(spot.xy()),
            w.path.last()
        )
    });
    match st.after_walk(goal, here) {
        AfterWalk::Failed => cx.f.world.complete(object, crate::game::combat::attack::FAILED),
        AfterWalk::Turn(a) => {
            c.moving = true;
            // CommandTurn's way: the standing turn is the movement controller's, the walk done once faced.
            w.running = false;
            w.turning = Some(a);
        }
        AfterWalk::Play => interact::controller_off(cx.f.world, object),
        AfterWalk::Nothing => {}
    }
    if let Some(line) = line {
        host.debug(&line);
    }
    Some(Outcome::Done)
}

/// A walk to a creature (ApproachRanged 0x007AA200, every run after the first, a search under way or a path walked): the
/// target tested valid, else -7 (ApproachTargetValid 0x007A59C0); the goal chosen again where the target has moved from where
/// the walk was sent (ApproachGoalMoved 0x007A50F0: within 4 m any move, beyond a move past 1.55 m; SetApproachGoal
/// 0x007A6CA0, vectors 1 and 3 the target's place), its search the move update's flag 3, a new one from call 1 even while one
/// is under way (0x007A9240); then the timeout, -10 (ApproachTimedOut 0x007A2210). Before the move update's own tests, as
/// there. A follow is none for a move away (its flag 5 skips the re-goal, 0x007AA4D0). Some where the step ends here.
fn follow<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let c = host.parts().0;
    let follow = c.follow?;
    if !(c.moving || c.searching.is_some()) || current_id(cx.f.world, object) != Some(follow.command) {
        return None;
    }
    let world = &*cx.f.world;
    let target = world.get(follow.target).map(|t| t.position);
    let gone = target.is_none()
        || approach::target_gone(
            world.is_dead(follow.target),
            follow.allow_dead,
            world.get(follow.target).map(|t| t.area) != world.get(object).map(|o| o.area),
            follow.target == object,
            0.0,
        );
    if gone {
        let c = host.parts().0;
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        c.band = None;
        c.talking = None;
        c.follow = None;
        c.searching = None;
        fail_walk(
            cx,
            host,
            crate::game::combat::attack::TARGET_DESTROYED,
            "loses its target",
        );
        return Some(Outcome::Done);
    }
    // A walk waiting for a creature in its way searches nothing (the move update answers at its head in state 4,
    // 0x007A9190); its re-goal is taken when the wait is out.
    let stop_left = host.stop_left(cx.f.world, object);
    let here = host.here();
    let c = host.parts().0;
    let waiting = matches!(c.blocked, Blocked::Waiting(_));
    let there =
        target.filter(|there| !waiting && approach::goal_moved(Some(follow.seen), here.xy(), there.xy(), stop_left))?;
    // The timeout is tested on the re-goal's run too: a target that keeps moving re-goals every update (ApproachTimedOut
    // 0x007A2210).
    let searched = c.searching.as_mut().and_then(|s| s.then.timer_mut());
    if searched.or(c.approach_timer.as_mut()).is_some_and(|a| a.timed_out()) {
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        c.searching = None;
        fail_walk(cx, host, TIMEOUT, "times out");
        return Some(Outcome::Done);
    }
    c.follow = Some(Follow {
        seen: there.xy(),
        ..follow
    });
    // A walk under way re-goals in place; a first search not yet answered starts again with what it was for (the first run's
    // own work, the auto modes and the goal chooser, run again on its call 1).
    let (range, then) = match c.searching.take() {
        Some(search) if !c.moving && search.command == follow.command => (search.range, search.then),
        _ => (follow.range, Then::Regoal),
    };
    c.searching = Some(Searching {
        command: follow.command,
        goal: there,
        range,
        calls: 0,
        then,
    });
    None
}

/// #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's on a move under way): the same
/// command, its way found again from where it is, run or walked as it now says; none found, it fails as a move with no way
/// does. A walker waiting for a creature in its way takes no new goal until the wait is out: the move update answers 0 at its
/// head in state 4, flag 3 or not (0x007A9190). Whether it was.
fn retarget<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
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
fn walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) -> bool {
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
    let here = host.here();
    let met_controlled = in_the_way(cx, host, here);
    // The move update's walk part then keeps the walker out of a conversation's space (`KeepWalkerOutOfConversation` 0x007A3B90,
    // called at 0x007A961A after the in-the-way reaction): in the dialogue mode only, a walker outside the box whose point two
    // personal spaces ahead (`CCCreature::PersonalSpace` 0x006A21A0, slot 0x9C) is inside it is held, state 4 with a timer of
    // 0x7FFFFFFF, and listed for the mode's leave.
    let w = host.parts().1;
    if cx.f.world.interface.game_mode == crate::gui::GameMode::Dialog && w.path.get(w.next).is_some() {
        let appearance = cx.f.world.get(object).map_or(0, |o| o.appearance);
        let space = crate::game::combat::attack::per_space_of(cx.ctx.data, appearance);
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
    arrive(cx, host, update_ms)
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
    let no_move_target = current.is_some_and(crate::ai::strafe::walk_takes_no_move_target);
    let in_combat = approach::is_in_combat(cx.f.world, object);
    let strafes = host.strafes();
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
    // The move update's walk part takes the attack target as the move target where it is within the approach range of the
    // move's goal (0x007A9430: `IsWithinCombatApproachRange` with the goal, the facing not checked), else clears it; a creature
    // with the strafe clips only. A walk whose data has flag 2 set (a use's) is not asked and clears it (0x007A93F6, `JNZ
    // 0x007a9482`).
    if no_move_target {
        w.clear_move_target();
    } else if strafes {
        let goal = w.path.last().copied().unwrap_or(here);
        let target = crate::ai::strafe::within_approach_range(&f, object, goal, false, w.move_target.is_some());
        w.take_move_target(target);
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
    let here = host.here();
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
    // A turn in flight (sub-actions 40 and 42, `TurnToward` 0x007A51F0) is run again each run: within a degree it is done
    // (0x007A53F8: the controller's turn stopped), over it a creature whose effects' bit 2 is set fails -8 (0x007A5301), else
    // it steps again.
    if let Some(target) = w.turning
        && w.next >= w.path.len()
        && c.band.is_none()
    {
        match turn_run(cx.f, object, w.orientation, target) {
            // A turn already under way (flag 0 set) found within a degree: the controller is given the way and stepped
            // once more (0x007A5336 to 0x007A53E2) before its goal is let go (0x007A53FC, 0x007A5403).
            TurnRun::Done => {
                let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
                w.turn_toward_update(drawn, target, update_ms as i32);
                w.turning = None;
            }
            TurnRun::Disabled => {
                c.moving = false;
                c.talking = None;
                w.drop_walk();
                cx.f.world.complete(object, crate::game::combat::attack::TURN_DISABLED);
                host.say(format!("{now:.2} s: object {object}'s turn is disabled"));
                return false;
            }
            TurnRun::Turning => {}
        }
    }
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
    let (c, w) = host.parts();
    if let Some(target) = w.turning {
        w.turn_toward_update(drawn, target, update_ms as i32);
    }
    if c.band.is_some() || w.next < w.path.len() || w.speed > STOPPED_SPEED || w.turning.is_some() {
        hold_fails(cx, host);
        return false;
    }
    true
}

/// A walk ended in its band or at its path's end: a use's sub-action 21, a talk's turn and speech, a move to a location's
/// turn to its orientation, then the command done (an interaction's walk going on to its next step). Whether the step ends
/// here.
fn arrive<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) -> bool {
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
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
    let c = host.parts().0;
    if let Some(target) = c.talking.take() {
        match c.talk_face.take() {
            // Sub-action 40 after the walk to the spot (0x007452A0): TurnToPoint (0x007A6AF0) turns toward the target's place,
            // `TurnToward` (0x007A51F0) on the normalised way to it ([`crate::game::combat::attack::turn_to_point_way`]), and the talk follows the turn.
            Some(point) => {
                let facing = crate::game::combat::attack::turn_to_point_way(point, host.here());
                let (c, w) = host.parts();
                // Its first run (`TurnToward` 0x007A51F0, `turn_run`): done within a degree, -8 over it disabled.
                match turn_run(cx.f, object, w.orientation, facing) {
                    TurnRun::Disabled => {
                        cx.f.world.complete(object, crate::game::combat::attack::TURN_DISABLED);
                        return true;
                    }
                    // Faced already: the talk follows at once, as with no turn.
                    TurnRun::Done => begin_talk(cx.f.world, c, target, object),
                    TurnRun::Turning => {
                        c.talking = Some(target);
                        c.moving = true;
                        w.running = false;
                        w.turning = Some(facing);
                        w.turn_toward_update(drawn, facing, update_ms as i32);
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
    let (c, w) = host.parts();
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
        // Sub-action 42's first run (`TurnToward` 0x007A51F0, `turn_run`): -8 over a degree disabled; done within one, the
        // command then ending with the walk as a turn that is over does.
        match turn_run(cx.f, object, w.orientation, location) {
            TurnRun::Disabled => {
                cx.f.world.complete(object, crate::game::combat::attack::TURN_DISABLED);
                return true;
            }
            TurnRun::Done => {}
            TurnRun::Turning => {
                w.turning = Some(location);
                w.turn_toward_update(drawn, location, update_ms as i32);
            }
        }
        c.moving = true;
        w.running = false;
        return true;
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

/// One run of the walk through places of the creature's command under way (0x007A9BD0, once an update, [`crate::ai::multi_move`]):
/// the sub-action's answer, 0 going on, 1 done (the last place passed), or a failure (-4, -8, -9); none where the creature has
/// no such walk for its command. `met` is the in-the-way pass's meeting the controlled creature this update. The walker's path
/// goes into the controller's current slot for the run and is taken back after; the events it raises run on the creature's
/// script at once (`RunEventScript`, 0x007A9BD0), after the update's walk, before the next update.
fn walk_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, met: bool) -> Option<i32> {
    let object = cx.object;
    let mut points = host.parts().0.points.take()?;
    if current_id(cx.f.world, object) != Some(points.command) {
        return None;
    }
    let here = host.here();
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and 0,
    // [`first_goals`]), from where the creature stands.
    let goals = (!points.walk.begun).then(|| {
        first_goals(
            cx.f.world,
            &cx.ctx,
            cx.grid.as_deref(),
            object,
            here.xy(),
            &points.walk.places,
            points.range,
        )
    });
    let Points { walk, slots, .. } = &mut points;
    let (c, w) = host.parts();
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut w.path);
        slot.next = w.next;
        slot.search = w.search.take();
        slot.blocked = c.blocked;
    }
    let mut mover = MultiMoveWalker {
        world: &mut *cx.f.world,
        ctx: cx.ctx,
        grid: cx.grid.as_deref_mut(),
        object,
        here,
        walker: &mut *w,
        stall: &mut c.stall,
        slots: &mut *slots,
        ms: cx.frame_ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut mover, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut mover);
    let reached = std::mem::take(&mut mover.reached);
    let slot = slots.current();
    w.path = std::mem::take(&mut slot.path);
    w.next = slot.next;
    w.search = slot.search.take();
    c.blocked = slot.blocked;
    deliver_reached(reached, object, |event| {
        cx.f.run_event_script(object, event);
    });
    if answer == 0 {
        host.parts().0.points = Some(points);
    }
    Some(answer)
}

/// The walk through places ended with the sub-action's answer: 1 done; any other its failure, whose end drops the walk with no
/// stop clip (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk` 0x006A2A20). The pause plays, as a move's end
/// has it.
fn end_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, answer: i32) {
    let object = cx.object;
    let c = host.parts().0;
    c.moving = false;
    c.points = None;
    if answer == SUCCESSFUL {
        cx.f.world.complete(object, SUCCESSFUL);
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if host.parts().1.held.is_none() {
            host.enter_idle();
        }
    } else {
        host.parts().1.drop_walk();
        cx.f.world.complete(object, answer);
        host.play_pause();
    }
}

/// `Commands::SheathingStart` (0x007429F0): two sub-actions, the wait (36, `PUSH 0x24` at 0x00742A65) of the command's int 1
/// milliseconds (`GetInteger(1)` set as the wait's int 0, 0x00742A4B..0x00742A55), then the draw or sheathe (48, `PUSH 0x30`
/// at 0x00742A9E) on a copy of the command's data, both linked at the back (`PUSH 0` at 0x00742A5E and 0x00742A9B) and
/// untimed (Length 0, `PUSH 0` at 0x00742A5A and 0x00742A97: the wait takes its length from its int 0). The wait gives way
/// to a soft clear (byte +4 0, `PUSH 0` at 0x00742A5C), the draw or sheathe does not (byte +4 1, `PUSH 0x1` at 0x00742A99;
/// `Object::sheathing_wait`). A wait of no time left is done on
/// its first run (`CSSubActionHandler::Wait` 0x007A20C0: `RemainingMs` <= 0) and the runner (0x0073CB60) goes on to the next
/// sub-action in the same run, so the draw or sheathe begins at once.
fn sheathing_start<N>(world: &mut World, host: &mut dyn CommandHost<N>, object: u32, command: &CommandData, now: f32) {
    let wait = crate::game::performing::sheathing_wait(command);
    if wait > 0.0 {
        if let Some(o) = world.get_mut(object) {
            o.sheathing_wait = Some(command.id);
        }
        host.parts().0.until = Some(now + wait);
        return;
    }
    host.sheathing(world, object, command, now);
}

/// The Sheathing command under way whose wait (sub-action 36, [`sheathing_start`]) has just run out, its mark taken: the draw
/// or sheathe (48) is now its front sub-action. None where the command under way is not one waiting.
fn sheathing_waited(world: &mut World, object: u32) -> Option<CommandData> {
    let o = world.get_mut(object)?;
    let waiting = o.sheathing_wait.take()?;
    o.current.as_ref().filter(|c| c.id == waiting).cloned()
}

/// With no sub-action under way, the next command (`StartNextCommand`): the one that ended is ended first (`EndShared`
/// 0x00746900, then the start), a command a load put back as under way resumed from its saved sub-actions (the engine's
/// restore calls no start handler, 0x00747100; DAOLib dev/SAVES.md :92), else begun by its kind's start.
fn begin_next<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, update_ms: f32) -> Outcome {
    let (object, now) = (cx.object, cx.now);
    let resumed =
        cx.f.world
            .get_mut(object)
            .filter(|o| o.current.is_some())
            .and_then(|o| o.resumed.take());
    // A 32 already under way is its sub-action 51's (0x007AAC10), which the effects' poses carry out, and was begun once. It is
    // not begun again each frame: one whose effect shows no pose here (a SimulateDeath, which the death draws; any effect with
    // no clip) came this far every frame, and its "begins command 32" filled the trace every 0.05 s (#240).
    if crate::game::effects::animation::executing_effect(cx.f.world, object) {
        return Outcome::Done;
    }
    let next = cx.f.world.start_next(object).cloned();
    // The command that ended is ended before the next begins (`StepCommands` 0x0073D320: `EndShared` 0x00746900, then
    // `StartNextCommand`): its stop reaches the walker before the next command's walk gives it a path.
    host.end_commands(cx.f.world, object);
    let Some(mut command) = next else {
        return Outcome::Done;
    };
    // The keys' drive (command 0x21, `Commands::DriveStart` 0x00745870) is carried out by the steering each frame
    // (`CSSubActionHandler::Drive` 0x007A8C20, [`crate::ai::drive`]), not begun here.
    if command.kind == crate::ai::drive::DRIVE {
        return Outcome::Done;
    }
    let mut resumed_animation = None;
    let mut resumed_mode = None;
    if let Some(subs) = resumed {
        match super::resume_of(&command, &subs) {
            Resume::Timed(seconds) => {
                host.parts().0.until = Some(now + seconds);
                host.say(format!(
                    "{now:.2} s: object {object} resumes its wait, {seconds:.2} s left"
                ));
                return Outcome::Done;
            }
            Resume::Animation {
                animation,
                phase,
                saved,
            } => resumed_animation = Some((animation, phase, saved)),
            Resume::Waypoint { index, mode } => {
                if let Some(first) = command.ints.get_mut(1) {
                    *first = index;
                }
                resumed_mode = Some(mode);
            }
            // Set up again, or run from its top: the handler's own first step (moves and turns re-path from where the creature
            // stands, a one-tick step runs whole).
            Resume::Begin => {}
        }
    }
    // #34, #277: run or walked is decided as each walk's path comes (`runs`); until then it walks.
    let (c, w) = host.parts();
    w.running = false;
    c.band = None;
    c.turned = false;
    // S5: a use-ability command is carried out by the use's carrier, from the next frame.
    if command.kind == USE_ABILITY {
        return Outcome::Done;
    }
    announce(
        host,
        format!(
            "{now:.2} s: object {object} begins command {} {:?} {:?}",
            command.kind, command.ints, command.floats
        ),
    );
    match command.kind {
        // ExecuteEffect (32): its start (0x00742B70) adds sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10),
        // which the effects' poses carry out and end.
        crate::game::commands::EXECUTE_EFFECT => Outcome::Done,
        ATTACK => begin_attack(cx, host, &command),
        START_CONVERSATION => {
            begin_conversation(cx, host, &command);
            Outcome::Done
        }
        INTERACT => {
            begin_interaction(cx, host, &command);
            Outcome::Done
        }
        TURN => {
            begin_turn(cx, host, &command, update_ms);
            Outcome::Done
        }
        SHEATHING => {
            sheathing_start(cx.f.world, host, object, &command, now);
            Outcome::Done
        }
        SWITCH_WEAPON_SETS => {
            switch_weapon_sets_start(cx, host, &command);
            Outcome::Done
        }
        FLY => {
            begin_flight(cx, host, &command);
            Outcome::Done
        }
        MOVE_TO_POINTS => {
            begin_points(cx, host, &command, resumed_mode);
            Outcome::Done
        }
        PLAY_ANIMATION => {
            begin_animation(cx, host, &command, resumed_animation);
            Outcome::Done
        }
        // A deathblow is the deathblow's carrier's, from the next frame.
        crate::game::commands::DEATHBLOW => Outcome::Done,
        _ => {
            begin_other(cx, host, &command);
            Outcome::Done
        }
    }
}

/// S5: an attack (`Commands::AttackStart` 0x00742FD0, [`crate::game::swing::attack_start`]): a target id naming no object adds no
/// sub-action, and the command, with none to run, ends with success at its next step; a dead one fails in its approach (-7).
/// The approach's kind and range are chosen here, once. The draw is the attack's own: the approach's overlay on the move,
/// else AttackPrepare's standing draw before the turn (0x007A4F90).
fn begin_attack<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) -> Outcome {
    let object = cx.object;
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let Some(start) = crate::game::swing::attack_start(cx.f, object, target, command, cx.now) else {
        cx.f.world.complete(object, SUCCESSFUL);
        return Outcome::Done;
    };
    host.parts().0.attack = Some(start);
    Outcome::Attack
}

/// A conversation, as CommandStartConversation's start does it ([`super::talk_approach`], 0x007452A0): the speaker walks within
/// reach of a target with no interaction radius (sub-action 15, reach max(3, PerSpace + 1)), or to the spot before one that
/// has a radius, if it is farther than that spot (sub-action 14, float 0 its PerSpace), else stays; then EVENT_TYPE_DIALOGUE
/// (18) is run on the target's script, its creator the speaker, on a copy of the command's data ([`super::speak_to`]: string 0
/// the dialog named, and no resources). After a walk to a spot the speaker first turns to face the target (sub-action 40: `talk_face`, taken at the walk's
/// end). The walk runs the move update 0x007A9130 from its first run (0x007AA200, 0x007A99B0): its search answers as a move's
/// ([`step_search`]), a door's 6 failing the command with -9 for the scripts to open the door.
/// Not kept: the follow's int 2 (`GetMovementMode` 0x00745250, stored at 0x007453D5), which only sub-action 15's first run
/// reads for its `SetWeaponState` (0x007AA200 at 0x007AA4AB), a part of that handler [`step_search`] does not model for any
/// walk.
fn begin_conversation<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let object = cx.object;
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    // The target's orientation as it stands, +0x130..+0x138 (0x007453EC..0x0074540A), tilted or zero as it may be:
    // `talk_approach` normalises it in 3-D (`Vector3::Normalized` 0x00451A30, CALL at 0x00745414).
    let Some((there, radius, facing)) =
        cx.f.world
            .get(target)
            .map(|o| (o.position, o.interaction_radius, o.orientation))
    else {
        // The exe faults on a missing target (no check at 0x00745355).
        cx.f.world.complete(object, crate::game::combat::attack::FAILED);
        return;
    };
    let personal_space = crate::game::combat::attack::per_space(cx.f, object);
    let here = host.here();
    let c = host.parts().0;
    c.talk_face = None;
    let (goal, range, follows) = match super::talk_approach(radius, personal_space, there, facing, here) {
        TalkApproach::Follow { reach } => {
            if super::within_talk_reach(here.xy(), there.xy(), reach) {
                begin_talk(cx.f.world, c, target, object);
                return;
            }
            (there, (reach, 0.0), true)
        }
        TalkApproach::ToSpot { spot, range, face } => {
            c.talk_face = Some(face);
            // Sub-action 14's first run ([`move_to_location`]) on the start's fresh data (0x00745538..0x00745556: float 0 and vector 0,
            // no int 2, so no weapon state): a speaker already within its PerSpace of the spot has arrived, and the turn
            // (sub-action 40) and the talk follow as after the walk.
            let Some((spot, range)) = move_to_location(cx, host, spot, (range, 0.0), 0) else {
                host.parts().0.talking = Some(target);
                let update_ms = cx.update_ms;
                arrive(cx, host, update_ms);
                return;
            };
            (spot, range, false)
        }
        TalkApproach::Here => {
            begin_talk(cx.f.world, c, target, object);
            return;
        }
    };
    let c = host.parts().0;
    c.follow = follows.then_some(Follow {
        command: command.id,
        target,
        seen: there.xy(),
        range,
        allow_dead: command.flag(FLAG_ALLOW_DEAD),
    });
    c.searching = Some(Searching {
        command: command.id,
        goal,
        range,
        calls: 0,
        then: Then::Talk { target },
    });
    step_search(cx, host);
}

/// The interact command (type 37, 0x00743690, [`crate::game::commands::interact`]): the walk to the spot or the partner is sub-action 14 or 15's
/// (the move update's search, [`step_search`]), then the turn, then the animation.
fn begin_interaction<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let object = cx.object;
    match interact::begin(cx.f.world, cx.ctx.data, object, command) {
        Err(status) => cx.f.world.complete(object, status),
        Ok((st, walk)) => {
            let playing = st.playing();
            let c = host.parts().0;
            c.interact = Some(st);
            if let Some(goal) = walk {
                c.searching = Some(Searching {
                    command: command.id,
                    goal,
                    range: (interact::REPOSITION_RANGE, 0.0),
                    calls: 0,
                    then: Then::Interact,
                });
                step_search(cx, host);
            } else if playing {
                // Sub-action 53's first run: the controller off (interaction count 0, +0x778; +0x420, manual placement).
                interact::controller_off(cx.f.world, object);
            }
        }
    }
}

/// A turn to a facing (the game's degrees, as GetFacing gives them): turned toward at the mover's rate (sub-action 42,
/// TurnToward: commands.md; `Commands::TurnStart` 0x00742200 adds sub-action 42 with the command's data), done once faced. Its
/// end (`Commands::TurnEnd` 0x00746E10) zeroes the controller's desired facing and sets its state 0 before the shared end: the
/// walker's own stop when the turn is done. The standing turn, its clip over 30 degrees out of combat, is the movement
/// controller's (state 4).
fn begin_turn<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData, update_ms: f32) {
    let object = cx.object;
    // CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the engine's.
    let target = super::turn_to(command);
    let drawn = crate::world::objects::scene::controller_drawn(cx.f.world, object);
    let (c, w) = host.parts();
    // Sub-action 42's first run (`TurnToward` 0x007A51F0, `turn_run`): done within a degree, -8 over it disabled.
    match turn_run(cx.f, object, w.orientation, target) {
        TurnRun::Disabled => {
            cx.f.world.complete(object, crate::game::combat::attack::TURN_DISABLED);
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

/// `Commands::SwitchWeaponSetsStart` (0x00743570): sub-action 22 (`PUSH 0x16` at 0x007435F2) on fresh data whose int 0 is the
/// command's (0x007435DC..0x007435E6), ForScript_SwitchWeaponSet ([`crate::game::items::switch_weapon_set`]); then, where the weapons were
/// drawn when the command began (`CCCombatData::WeaponsDrawn`, CALL 0x00743601, read before either sub-action runs), sub-action
/// 48 (`PUSH 0x30` at 0x0074364B) on fresh data whose int 0 is 1, a draw (0x00743631..0x0074363F) and no flag set. Both are
/// linked at the back and untimed (`PUSH 0`, `PUSH 0x1`, `PUSH 0` at 0x007435EB and 0x00743644). The draw is the Sheathing's
/// own (`CommandHost::sheathing`): done at once where the new set is drawn already, else its clip plays and ends the command,
/// as when the new set's style asks both hands drawn and the off hand is not. The new set's models are the figure's redraw's,
/// as `OnItemEquipped` rebuilds the model (0x006C16E0). 0x007435A6: the object's creature cast (slot 0x10) null, the start
/// answers 0 and adds no sub-action: anything but a creature does nothing and the command ends in success with no sub-action
/// to run (`CCObject::StepCommands` 0x0073D320).
fn switch_weapon_sets_start<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let Some(drawn) =
        cx.f.world
            .get(object)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            .map(crate::world::creature::weapons_drawn)
    else {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    };
    let set = command.ints.first().copied().unwrap_or(NEXT_WEAPON_SET);
    crate::game::items::switch_weapon_set(cx.f, object, set);
    if !drawn {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    let draw = CommandData {
        ints: vec![DRAW],
        ..CommandData::default()
    };
    host.sheathing(cx.f.world, object, &draw, now);
}

/// A flight (`Commands::FlyStart` 0x00742C30: sub-action 47, commands.md). Its sub-action (`CSSubActionHandler::Fly` 0x007A2B60,
/// [`super::fly_at`]) fails a place further than 30 m on the ground, or one with no straight way where the command's flag 0 is
/// clear (-4); at the place and facing it it is done. Otherwise it switches the controller collision off at once where the
/// chosen clip has no event 0x23 (0x007A2F86) and adds sub-action 37 of the clip (0x007A3053), which the command then runs.
/// `Commands::FlyEnd` (0x00747330) switches the collision back on however the command ends (core's `command_completed`).
///
/// Sub-action 37 (`CSSubActionHandler::PlayAnimation` 0x007A4390) on its first run: the clip played at the commands' blend 2.5,
/// its int 7 unset. `ApplyAnimationPlacement` (0x007A3370) sets the root motion's target place (flag 1, vector 1) and target
/// yaw (flag 2, float 2), clears the movement controller's desired facing (`SetDesiredFacing` of the zero vector, CALL at
/// 0x007A33CB) and ends the ease at float 1 of the step, at least 101 ms ([`crate::game::sync::end_ms`]). The walk is dropped
/// (`CCCreature::DropWalk`), and the command lasts the step (`CCCreature::AnimationStepLength`, CALL 0x006957A0 at 0x007A4457):
/// its end is the sub-action's answer 1 ([`Carrying::until`]).
fn begin_flight<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    // 0x00742C60: a non-creature owner (slot 0x10's cast null) answers 0, adds no sub-action and is not moved.
    let is_creature =
        cx.f.world
            .get(object)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    let mut answer = SUCCESSFUL;
    if let (true, Some(l)) = (is_creature, command.location) {
        let mover = mover_of(cx.ctx.data, cx.f.world, object);
        // `CCCreature::PersonalSpace` (0x006A21A0, slot 0x9C), within which the turn clips by angle are asked.
        let personal_space = crate::game::combat::attack::per_space(cx.f, object);
        // The grid `CanWalkStraight` looks up is the from location's area's (+0x20), and Fly gives both of its locations the
        // creature's own area (+0x254 read at 0x007A2D29, stored at 0x007A2D51 and 0x007A2D62), never the command location's:
        // the walk grid held, which is that area's.
        let grid = cx.grid.as_deref();
        let walks = |from: Vec3, to: Vec3| {
            // `CanWalkStraight` (0x00A46710) with flags 1 and 1 (PUSH 1, PUSH 1 at 0x007A2D40): the creature stamps and the
            // placeable counter not minded. With no grid held the walk test fails.
            WalkGrid::can_walk_straight(grid, from, to, mover, true, true)
        };
        let skip_walk_test = command.flags.first().copied().unwrap_or(false);
        let flight = super::fly_at(
            cx.f.world,
            object,
            &l,
            skip_walk_test,
            personal_space,
            &walks,
            &|row| host.has_clip(row),
            &|row| host.fly_clip(row),
        );
        match flight {
            Fly::Failed(code) => answer = code,
            Fly::Done => {}
            Fly::Play {
                clip,
                facing,
                fraction,
                no_collision,
            } => {
                if no_collision {
                    crate::ai::movement::disable_controller_collision(cx.f.world, object); // CALL at 0x007A2F86
                } else if let Some(events) = host.fly_clip(clip) {
                    host.controller_off_at(now + crate::ai::movement::ms_seconds(events.collision_ms));
                }
                let seconds = host.step_seconds(cx.f.world, object, clip);
                let placement = Placement {
                    position: Some(l.position),
                    facing: Some(facing),
                    percentage: fraction,
                };
                host.fly_played(clip, seconds, placement);
                let (c, w) = host.parts();
                w.desired_facing = Vec3::ZERO;
                w.drop_walk();
                c.until = Some(now + seconds.max(0.0));
                return;
            }
        }
    }
    cx.f.world.complete(object, answer);
}

/// A move through several places (`Commands::MoveToPointsStart` 0x007457C0: sub-action 52, 0x007A9BD0), its first run now and
/// one each update after ([`walk_points`]): the places walked in turn, the way to the next searched ahead, the script told at
/// each, the first again after the last where it loops.
fn begin_points<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    resumed_mode: Option<i32>,
) {
    let object = cx.object;
    // Int 2, `GetMovementMode` (0x00745250) as the start asks it at 0x007457C0; a load's resume keeps the saved one.
    let mode = resumed_mode.unwrap_or_else(|| crate::ai::drive::creature_movement_mode(cx.f.world, object));
    let Some(points) = Points::of(command, mode) else {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    };
    let c = host.parts().0;
    c.points = Some(points);
    c.moving = true;
    if let Some(answer) = walk_points(cx, host, false).filter(|a| *a != 0) {
        end_points(cx, host, answer);
    }
}

/// A PlayAnimation, stepped as the exe's sub-action runs it (the host's step); it may end on its first step. Resumed (flag 0
/// set): at the animation and the phase the record names, for what is left of its step. The exe's handler makes no play call
/// then (0x007A4390); the clip the creature shows is the loop the loader plays from its start (`CCObject::LoadFromStruct`
/// 0x00698ED0, ObjectLoopingAnimation), the step's phase 1 ([`super::resumed_clip_plays`]); a one-shot's step runs out with the
/// creature standing. The loader records it as the current animation (`SetCurrentAnimation` at 0x00699045).
fn begin_animation<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    resumed: Option<(i32, u8, crate::game::commands::Subaction)>,
) {
    let (object, now) = (cx.object, cx.now);
    if let Some((animation, phase, saved)) = resumed {
        // The step is where the record puts it: TimeIndex gone of Length, and the record's other fields as read (a save taken
        // now keeps them).
        let length = saved.length_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        let elapsed = (saved.elapsed_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND).min(length);
        // The lead the record holds (its int 5), which the steps before the save may have raised or cleared.
        let lead = saved.ints.get(5).copied().unwrap_or(0);
        host.parts().0.animation = Some(PlayingAnimation::resumed(command, animation, phase).with_lead(lead));
        if super::resumed_clip_plays(phase) {
            host.play_looping(animation);
        }
        let c = host.parts().0;
        c.until = Some(now + length - elapsed);
        c.step = Some((now - elapsed, length));
        c.kept = Some(saved);
        return;
    }
    host.parts().0.kept = None;
    // The tree change a kind 0 or 1 carries is sub-action 5 at the front: carried out before the clip plays.
    if let Some((order, true)) = crate::game::performing::animation_tree_order(command)
        && let Some(o) = cx.f.world.get_mut(object)
    {
        o.creature.tree_orders.push(order);
    }
    host.parts().0.animation = Some(PlayingAnimation::new(command));
    host.step_animation(cx.f.world, object, now);
}

/// The other commands: a use of an object, a move to an object, a move or a jump, else a wait.
fn begin_other<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let world = &*cx.f.world;
    let to_placeable = command.kind == MOVE_TO_OBJECT
        && command
            .objects
            .first()
            .and_then(|o| world.get(*o))
            .is_some_and(|t| t.kind == crate::world::state::object::ObjectType::Placeable);
    if command.kind == USE_OBJECT || to_placeable {
        begin_use(cx, host, command);
        return;
    }
    let to_object = command.kind == MOVE_TO_OBJECT && command.objects.first().is_some_and(|o| world.get(*o).is_some());
    if to_object {
        begin_move_to_object(cx, host, command);
        return;
    }
    if matches!(
        command.kind,
        MOVE_TO_LOCATION | MOVE_TO_OBJECT | JUMP_TO_LOCATION | JUMP_TO_OBJECT
    ) {
        begin_move(cx, host, command);
        return;
    }
    match super::wait_end(command, now) {
        // `CSSubActionHandler::Wait` (0x007A20C0) runs in the step that starts it (`StepCommands` 0x0073D320 runs the command
        // after `StartNextCommand`): a wait of no milliseconds has nothing left (`RemainingMs` 0x007A1AE0 answers 0 for a
        // Length not above 0) and is done on that first run.
        Some(until) if until <= now => {
            cx.f.world.complete(object, SUCCESSFUL);
            announce(host, format!("{now:.2} s: object {object} completes its command"));
            host.play_pause();
        }
        Some(until) => host.parts().0.until = Some(until),
        None => cx.f.world.complete(object, crate::game::combat::attack::FAILED),
    }
}

/// A use of an object (CommandUseObject, a click on a placeable), as lib-agent-2 read the engine (sub-actions 4 and 21): a walk
/// to its melee-ring spot (the placeable's patch for its state turned by its facing, a 0.5 m margin, the user's PersonalSpace
/// and its InteractRadius out), then EVENT_TYPE_USE queued to it, the user its creator, int 0 whether the user is on its front
/// side; no animation, and the command done once USE is queued. Arrival is any of: within 1.0 of the placeable's centre, no
/// farther from it than the spot is, or on the spot (0x0074D0A0). A path barred by a door (answer 6) ends the command with -9
/// and the blocker, the scripts' to answer. The use's checks (sight, the state's actions) and the action kept for
/// GetPlaceableAction are the arrival's ([`use_placeable`]). A move to a placeable is the same walk: `MoveToObjectStart`
/// (0x00746F00) adds sub-action 4 where the target's slot 0x24 (its placeable cast) is not null, ApproachMelee, which asks the
/// placeable's use spot (its slot 0x98, `GetUseSpot` 0x0074F240) and ends on slot 33's arrival; no sub-action 21 follows it,
/// so nothing is used.
///
/// `Commands::UseObjectStart` (0x00745920) builds the use's walk on fresh data, not the command's: object 0 the target, flag 1
/// (the run, [`run_flag`]), flag 2 (no move target, [`crate::ai::strafe::walk_takes_no_move_target`]), floats 0 and 1 at 0 and
/// float 3 the user's PersonalSpace (its slot 0x9C), so the command's float 5 arms no countdown. A user that is no creature
/// (its slot 0x10 cast null, `JZ 0x00745a30`) gets sub-action 21 alone: the use from where it stands.
/// The walk's int 2 (`GetMovementMode` 0x00745250, stored at 0x00745A1B) is asked here, where ApproachMelee's first run hands
/// it to `SetWeaponState` (0x007AA76E).
/// Not kept: the null user's answer 0 (`JZ 0x00745a78`), which `CSCommandHandler::Start` (0x00742DA0) never passes; and the data's
/// allocations and their nulls (`operator_new` 0x0074598F, 0x00745A32), as the data is values here.
fn begin_use<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let uses = command.kind == USE_OBJECT;
    let Some(target) = command.objects.first().copied() else {
        cx.f.world.complete(object, crate::game::combat::attack::FAILED);
        return;
    };
    // `Commands::UseObjectStart` (0x00745920): a user whose creature cast (slot 0x10, 0x00745960) is null gets no walk (JZ
    // 0x00745a30 past sub-action 4), only the use itself, sub-action 21 (0x00745A6C), whose checks are the arrival's.
    let creature =
        cx.f.world
            .get(object)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    if uses && !creature {
        use_placeable(cx, host, target);
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    // ApproachTargetValid (0x007A59C0, called with no away distance and dead not allowed, 0x007AA5C3..0x007AA5D3): a target
    // gone, dead (any object whose health is at or below 0), in another area or the user itself fails -7 (0x007AA5DC).
    if use_target_gone(cx.f.world, object, target) {
        cx.f.world
            .complete(object, crate::game::combat::attack::TARGET_DESTROYED);
        return;
    }
    let Some(there) = cx.f.world.get(target).map(|o| o.position) else {
        return;
    };
    let here = host.here();
    let personal_space = crate::game::combat::attack::per_space(cx.f, object);
    // A body bag's use radius asks for the appearance it holds (`GetBodyBagPersonalSpace` 0x0074CC30, from `MeleeRingSpot`
    // 0x0074F305), which is cached at the first ask (`CacheBodyBagAppearanceType` 0x0074CB30).
    crate::world::doors::cache_body_bag_appearance_type(cx.f.world, target, None);
    let Some(spot) = ask_use_spot(cx, host, target, personal_space) else {
        // COMMAND_FAILED_NO_SPACE_IN_MELEE_RING.
        cx.f.world.complete(object, crate::game::swing::NO_SPACE);
        return;
    };
    // ApproachMelee's first run answers 1 where slot 33 says the creature is in reach (`CALL EDX` of [vtable + 0x84] at
    // 0x007AA749, `MOV EAX, 0x1` at 0x007AA74F).
    if approach::in_melee_reach(there, here, spot) {
        if uses {
            use_placeable(cx, host, target);
        }
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    // A first run that walks sets the weapon state over the legs (`SetWeaponState(creature, int 2, 1)`, 0x007AA75D..0x007AA76E)
    // from the mode the start stored as int 2 (`GetMovementMode` 0x00745250 for the command's type, both listed: CALL at
    // 0x00745A11 for a use, at 0x0074705C for a move to an object), asked in this same step.
    let mode = crate::ai::drive::creature_movement_mode(cx.f.world, object);
    host.set_weapon_state(cx.f.world, object, mode, now);
    // The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA6A8). A use's sub-action 4 has
    // fresh data (`CDataArrays::CDataArrays` at 0x007459A5, floats 0, 1 and 3 alone set), so its float 5 is 0 and it never
    // times out; a move to a placeable's (0x00746F00) is a copy of the command's, which may carry one.
    let timer = (!uses)
        .then(|| approach::approach_timeout(command))
        .flatten()
        .map(|t| Approach::new(now, Some(t)));
    // ApproachMelee's first run goes on to the move update 0x007A9130 (0x007AA7BA), whose search answers as a move's
    // ([`step_search`]); a -9 there whose blocker is the target asks the spot again.
    host.parts().0.searching = Some(Searching {
        command: command.id,
        goal: spot.xy().extend(0.0),
        range: (0.0, 0.0),
        calls: 0,
        then: Then::Use {
            target,
            personal_space,
            retried: false,
            uses,
            timer,
            // The first run of a walk to an object that is no creature: vector 3 the target's place (0x007AA6E6) and int 3
            // 1500 (0x007AA726).
            renew_ms: approach::USE_SPOT_RENEW_MS,
            seen: there.xy(),
        },
    });
    step_search(cx, host);
}

/// `CSSubActionHandler::ApproachTargetValid` (0x007A59C0) as `ApproachMelee` asks it of its target on every run (no away
/// distance, dead not allowed): false is the target gone ([`approach::target_gone`]).
fn use_target_gone(world: &World, object: u32, target: u32) -> bool {
    world.get(target).is_none_or(|t| {
        approach::target_gone(
            world.is_dead(target),
            false,
            Some(t.area) != world.get(object).map(|o| o.area),
            target == object,
            0.0,
        )
    })
}

/// The use spot `ApproachMelee` asks of its target (its slot 0x98, at 0x007AA64E and 0x007AA96C, 5th argument 0) for the user
/// at its place: an object that is no placeable nor creature answers its own place (`CCObject::MeleeRingSpot` 0x0069A0E0),
/// its height its own; a placeable its use spot on the ground under it (`CCPlaceable::GetUseSpot` 0x0074F240). None where the
/// melee ring has no room.
fn ask_use_spot<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    target: u32,
    personal_space: f32,
) -> Option<Vec3> {
    let object = cx.object;
    let here = host.here();
    let t = cx.f.world.get(target)?;
    let base = crate::world::objects::melee_ring_spot(t);
    // The user's IsLocationSafe probe for the spot's GetSafeLocation calls (creature check 0, 0x0074F56A and 0x0074F5F3).
    let probe = cx.f.safe_probe(object, false);
    match (base, cx.grid.as_deref()) {
        (Some(base), _) => Some(base),
        (None, None) => Some(t.position.xy().extend(0.0)),
        (None, Some(g)) => {
            // The user's `GetHeight(1)` (0x006A1A30), its eye for the spot's sight test.
            let eye = cx.f.world.get(object).map_or(
                crate::game::combat::attack::DEFAULT_HEAD,
                crate::game::combat::attack::head_height,
            );
            host.use_spot(g, t, here, personal_space, eye, false, &probe)
                .map(|s| s.extend(g.grid_height_at(s)))
        }
    }
}

/// The later runs of a walk to a use spot (`ApproachMelee` 0x007AA560 with its flag 0 set, toward an object that is no
/// creature: a search under way or a path walked), before the move update's own tests and in the exe's order: the target
/// tested valid, else -7 ([`use_target_gone`], 0x007AA5D3); a creature whose effects stop its movement fails -8 (0x007AA870,
/// `TEST AL, 0x1`); slot 33's arrival at the walk's spot (vector 1) answers 1 for a placeable that is no door
/// ([`approach::use_arrived`], 0x007AA893..0x007AA8D7), the walk done ([`arrive`]); the spot asked again where it is due
/// ([`approach::use_spot_due`]: each 1500 ms, or the target moved from where the spot became the goal), none found -5
/// (0x007AA970); a spot more than 0.1 m from the walk's own is the new goal (vector 1, SetApproachGoal 0x007A6CA0 and its
/// flag 3: searched afresh from where the walker is, no stop asked) and the target's place now is vector 3 (0x007AAA1A). The
/// timeout after them (0x007AAA25) is the walk's ([`walk`]) and the search's ([`step_search`]). Some where the step ends
/// here.
///
/// Left out: the -3 for a null creature, sub-action or data (0x007AA585, 0x007AA5A1) and for a creature in no area
/// (0x007AA5F7), which no start passes (`Commands::UseObjectStart` 0x00745920 and `MoveToObjectStart` 0x00746F00 add
/// sub-action 4 for a creature they have, with data they made) and no command's step meets (it runs for the creatures of
/// the world's areas, and ApproachTargetValid has held the target's area to the walker's by then).
fn use_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let command = current_id(cx.f.world, object)?;
    let c = host.parts().0;
    // The walk's own state: its search's while one is under way (a later run: called once already, or a spot asked again),
    // else its path's.
    let (mut using, searching) = match c.searching.as_ref() {
        Some(Searching {
            command: asked,
            goal,
            calls,
            then:
                Then::Use {
                    target,
                    personal_space,
                    retried,
                    uses,
                    renew_ms,
                    seen,
                    ..
                },
            ..
        }) if *asked == command && (*calls > 0 || *retried) => (
            Using {
                target: *target,
                spot: *goal,
                uses: *uses,
                personal_space: *personal_space,
                renew_ms: *renew_ms,
                seen: *seen,
            },
            true,
        ),
        Some(_) => return None,
        None if c.moving => (c.using?, false),
        None => return None,
    };
    if searching {
        // The search's goal is flat: vector 1's height is the spot's own.
        let floor = use_spot_floor(cx, using.target, using.spot.xy());
        using.spot = using.spot.xy().extend(floor);
    }
    let target = using.target;
    let failure = if use_target_gone(cx.f.world, object, target) {
        Some((
            crate::game::combat::attack::TARGET_DESTROYED,
            "loses the target of its walk to a use spot",
        ))
    } else if crate::game::combat::attack::movement_disabled(cx.f, object) {
        Some((
            crate::game::combat::attack::TURN_DISABLED,
            "cannot move on its walk to a use spot",
        ))
    } else {
        None
    };
    if let Some((status, line)) = failure {
        fail_use_walk(cx, host, status, line);
        return Some(Outcome::Done);
    }
    // Slot 33 at vector 1 (0x007AA8D3), before the spot is asked again and before the timeout: the answer 1 (0x007AA74F).
    let here = host.here();
    if approach::use_arrived(cx.f.world, target, here, using.spot) {
        let (c, w) = host.parts();
        c.searching = None;
        c.growing = None;
        c.using = Some(using);
        w.stop_movement(true);
        let update_ms = cx.update_ms;
        return arrive(cx, host, update_ms).then_some(Outcome::Done);
    }
    let there = cx.f.world.get(target).map_or(Vec2::ZERO, |t| t.position.xy());
    let stop_left = host.stop_left(cx.f.world, object);
    // ApproachGoalMoved (0x007A50F0) of vector 3 to vector 0 (the target's place), int 3 less the update's milliseconds.
    let seen = using.seen;
    let due = approach::use_spot_due(&mut using.renew_ms, cx.update_ms as i32, || {
        approach::goal_moved(Some(seen), here.xy(), there, stop_left)
    });
    let mut asked = None;
    if due {
        let Some(new) = ask_use_spot(cx, host, target, using.personal_space) else {
            fail_use_walk(cx, host, crate::game::swing::NO_SPACE, "finds no use spot");
            return Some(Outcome::Done);
        };
        asked = approach::use_spot_moved(using.spot.xy(), new.xy()).then_some(new);
    }
    let c = host.parts().0;
    if let Some(search) = c.searching.as_mut() {
        if let Then::Use {
            retried,
            renew_ms,
            seen,
            ..
        } = &mut search.then
        {
            *renew_ms = using.renew_ms;
            // A search under way searched afresh to the new spot.
            if let Some(new) = asked {
                search.goal = new.xy().extend(0.0);
                search.calls = 0;
                *retried = true;
                *seen = there;
            }
        }
        return None;
    }
    match asked {
        // A walk under way: its path searched afresh to the new spot, the walker going on to the waypoint it was walking to.
        Some(new) => {
            c.searching = Some(Searching {
                command,
                goal: new.xy().extend(0.0),
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Use {
                    target,
                    personal_space: using.personal_space,
                    retried: true,
                    uses: using.uses,
                    timer: c.approach_timer.take(),
                    renew_ms: using.renew_ms,
                    seen: there,
                },
            });
        }
        None => c.using = Some(using),
    }
    None
}

/// A walk to a use spot failed on a later run of `ApproachMelee` (0x007AA560: -7, -8 or -5): its state let go, the walk
/// dropped and the command ended with `status`.
fn fail_use_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, line: &str) {
    let c = host.parts().0;
    c.approach_timer = None;
    c.moving = false;
    c.band = None;
    c.using = None;
    c.searching = None;
    c.growing = None;
    fail_walk(cx, host, status, line);
}

/// A move to an object that is no placeable (0x00746F00, commands.md; a placeable's is the use spot's walk): within float 0's
/// range of it (ApproachRanged, sub-action 15), or, where float 4 is set (MoveAwayFromObject), to the point
/// [`crate::game::approach::away_goal::flee_goal`] finds (0x007A5450, read: a straight walk to a point float 4 from the target, else no path).
fn begin_move_to_object<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let Some(target) = command.objects.first().and_then(|o| cx.f.world.get(*o)) else {
        return;
    };
    let (target_id, there, target_area) = (target.id, target.position.xy(), target.area);
    let here = host.here();
    // ApproachRanged (0x007AA200) clamps floats 0 and 1 first (ClampRangeFloats 0x007A2270), tests the band (WithinBand
    // 0x007A3090) and walks to a goal float 1 from the target ([`crate::ai::move_update::plain_goal`]).
    let (range, least) = approach::clamp_range(
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let away = command.floats.get(4).copied().unwrap_or(0.0);
    // ApproachTargetValid (0x007A59C0, the -7 exit of 0x007AA28B): a dead target, unless flag 13 allows it, or the creature
    // itself with no away distance, is a target gone. Tested here at the start, and on every later run of the approach by
    // [`follow`], as the engine does.
    let world = &*cx.f.world;
    if approach::target_gone(
        world.is_dead(target_id),
        command.flag(FLAG_ALLOW_DEAD),
        Some(target_area) != world.get(object).map(|o| o.area),
        command.objects[0] == object,
        away,
    ) {
        cx.f.world
            .complete(object, crate::game::combat::attack::TARGET_DESTROYED);
        return;
    }
    // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
    let flee = approach::asks_away_goal(away).then(|| crate::game::combat::attack::per_space(cx.f, object));
    // The approach (sub-action 15: 0x00746F00) runs the move update 0x007A9130 from its first run (0x007AA200): a search, as a
    // move's ([`step_search`]), unless the creature is in range already or flees (0x007A5450's straight walk: the goal's
    // RequestPath answers 1 at once). The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA312).
    let timer = approach::approach_timeout(command).map(|t| Approach::new(now, Some(t)));
    if super::approach_searches(flee.is_some(), here.xy(), there, range, least) {
        let c = host.parts().0;
        c.follow = flee.is_none().then_some(Follow {
            command: command.id,
            target: command.objects[0],
            seen: there,
            range: (range, least),
            allow_dead: command.flag(FLAG_ALLOW_DEAD),
        });
        c.searching = Some(Searching {
            command: command.id,
            goal: there.extend(0.0),
            range: (range, least),
            calls: 0,
            then: Then::Object { timer },
        });
        step_search(cx, host);
        return;
    }
    let mover = mover_of(cx.ctx.data, cx.f.world, object);
    let world = &mut *cx.f.world;
    let path = cx.grid.as_deref_mut().and_then(|g| {
        let Some(space) = flee else {
            return Some(vec![here]);
        };
        // The mover as the pathfinder sees it, its class too: a ghost (the wisps) minds no creature's stamp (kind 6).
        // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and puts it
        // back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3), in place; the target's is not lifted
        // (DAOLib dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is kind 6 and the straight walk
        // (Direct 0x00A626F0) fails at its first sample.
        let goal = g.with_lifted(object, |grid| {
            crate::game::approach::away_goal::choose_away_goal(
                here.xy(),
                there,
                away,
                space,
                // The function's own seed (`ChooseAwayGoal::s_randomSeed` 0x00C389D8), not the scripts' `Random`.
                &mut |n| world.random.away_goal_below(n.max(0) as u32) as i32,
                // IsFree's radius, half the size (`MovementPath::IsFree` 0x00A62A90).
                &|p, strict| grid.is_free_with(p, space * 0.5, false, strict),
                // `MovementPath::Direct(0, 1)` (0x00A626F0; PUSH 1, PUSH 0 at 0x007A5788 and 0x007A58D4): the creature stamps
                // minded, the placeable counter not.
                &|p| grid.direct_flagged(here, p.extend(here.z), mover, false, true),
                // GroundHeight (0x00685430 at 0x007A595D), before the stamp is put back.
                &|p| grid.ground(p),
            )
        })?;
        Some(vec![here, goal])
    });
    match path {
        Some(path) if path.len() >= 2 => {
            // The path is the whole walk here, its start the creature's place and its goal the away goal (`SetStart`
            // 0x00A62990, `SetGoal` 0x00A629C0 in `RequestPath` 0x0073EA80).
            let (start, goal) = (path[0], path[path.len() - 1]);
            let fighting = approach::fighting(cx.f.world, object);
            let (c, w) = host.parts();
            w.running = runs(run_flag(command), fighting, start, goal, &path);
            // Away from the target: the away goal is vector 1, float 2 = float 0 - float 1 (0x007A99E5's twin, 0x007AA2B5).
            c.band = path.last().map(|g| Band::ranged(g.xy(), range, least));
            w.path = path;
            w.next = 1;
            c.moving = true;
            c.approach_timer = timer;
            host.begin_move();
        }
        Some(_) => cx.f.world.complete(object, SUCCESSFUL),
        None => cx.f.world.complete_no_path(object),
    }
}

/// Moves and jumps: to a location's place, or to an object's. A group move's member sets off after its delay (#34,
/// [`super::move_start_at`]); else sub-action 14's first run ([`set_off`], `CSSubActionHandler::MoveToLocation` 0x007A99B0):
/// a creature already in the band of floats 0 and 1 about the place has arrived, else the first call of the move's search,
/// in the start's own update (the first run goes on to the move update, 0x007A9BB9): an answer due on a later call is
/// answer 4 now, asked again on the next update.
fn begin_move<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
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
        cx.f.world.complete(object, super::no_target_status(command.kind));
        return;
    };
    if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
        jump(cx, host, command, target);
        return;
    }
    // Sub-action 14's int 2 is the start's (`GetMovementMode` 0x00745250, CALL at 0x007456FB), asked before the delay.
    let mode = crate::ai::drive::creature_movement_mode(cx.f.world, object);
    if let Some(due) = super::move_start_at(command, now) {
        host.parts().0.start_at = Some(StartAt { due, mode });
        return;
    }
    set_off(cx, host, command, target, mode);
}

/// A move to a location's sub-action 14 from its first run ([`move_to_location`]) on the command's `place` and floats 0 and
/// 1, `mode` its int 2: arrived, the move's turn (sub-action 42) follows as after a walk ([`arrive`]); else the first call of
/// the move's search, in this update.
fn set_off<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData, place: Vec3, mode: i32) {
    let floats = (
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let Some((goal, range)) = move_to_location(cx, host, place, floats, mode) else {
        let update_ms = cx.update_ms;
        arrive(cx, host, update_ms);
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
fn move_to_location<N>(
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

/// A jump (`Commands::JumpToObjectStart` 0x007426D0 adds sub-action 32, `JumpToLocationStart` 0x00742770 sub-action 33, and each
/// answers 0 for no object; their reach is [`super::jump_reach`]; DAOLib dev/PATHFINDING.md, B): to GetSafeLocation's point
/// about the target, reachable, on the ground; with none the command fails and the creature stays. Without a grid, the target
/// as given. A jump to an object (`CSSubActionHandler::JumpToObject` 0x007A3C80) aims where [`crate::game::party::follow::jump_spot`] puts it by
/// the target's kind, turned as it says, in the target's area. A jump to a location (`CSSubActionHandler::JumpToLocation`
/// 0x007A4100) first plays the pause, past its refusals and whether or not a safe spot is then found (0x007A41F5).
fn jump<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData, target: Vec3) {
    let object = cx.object;
    let kind = command.kind;
    // JumpToLocation's own refusals (`CSSubActionHandler::JumpToLocation` 0x007A4100): the creature dead (slot 0x1D0 answering
    // 1, 0x007A41A5) or the location's area none (`GetAreaById` null, 0x007A41AD) fails the command; a creature in no area
    // that is a hero (+0x7D4 is 1) answers 0, the sub-action left as it is (0x007A41CA).
    let jump_area = (kind == JUMP_TO_LOCATION).then(|| {
        command
            .location
            .map_or(crate::scripting::value::OBJECT_INVALID, |l| l.area)
    });
    if let Some(area) = jump_area {
        let world = &*cx.f.world;
        if world.creature_dead(object)
            || world
                .get(area)
                .is_none_or(|a| a.kind != crate::world::state::object::ObjectType::Area)
        {
            cx.f.world.complete(object, crate::game::combat::attack::FAILED);
            return;
        }
        let in_area = world.get(object).and_then(|o| world.get(o.area)).is_some();
        if !in_area && world.is_hero(object) {
            return;
        }
        // Past its refusals the jump plays the pause (slot 0xB0, `CCCreature::Play(1, 1.0, -2.0, 1)` at 0x007A41F5), before the
        // safe spot is asked, so a jump that finds none stands in it too; the host plays it (`World::pause_plays`). Its fourth
        // argument lets the creature go of its pair (`after_play`, 0x006AA83B).
        cx.f.world.pause_plays.push(object);
        crate::animation::sync_align::after_play(cx.f.world, object, crate::game::performing::PAUSE_ROW, true);
    }
    let mut face = None;
    let mut jump_area = jump_area;
    let target = match (kind, command.objects.first()) {
        (JUMP_TO_OBJECT, Some(&to)) => {
            // JumpToObject's refusal of a jump to itself (the two ids equal, 0x007A3D1E): -3 before anything is drawn. Its
            // refusal of a dead creature (slot 0x1D0 answering 1, 0x007A3CFB) is not reached: the dead step no commands
            // (`step_commands`).
            if to == object {
                cx.f.world.complete(object, crate::game::commands::INVALID_DATA);
                return;
            }
            // Where the target's kind puts the creature and the way it is turned there (`jump_spot`).
            let (spot, facing) = crate::game::party::follow::jump_spot(cx.f, object, to).unwrap_or((target, None));
            face = facing;
            // The area is the target's (`CCObject::Area` 0x00695180 of the target at 0x007A3EE4); one in none answers -1
            // (0x007A3EED).
            let world = &*cx.f.world;
            let area = world.get(to).map(|t| t.area).filter(|&a| {
                world
                    .get(a)
                    .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
            });
            let Some(area) = area else {
                cx.f.world.complete(object, crate::game::combat::attack::FAILED);
                return;
            };
            jump_area = Some(area);
            // `MovementPath::Clear` (0x00A62F30 on `Movement`, 0x007A3F00) before the safe-location search.
            host.parts().1.clear_path();
            spot
        }
        // JumpToLocation (0x007A4100): a party member sent onto the controlled creature's own spot takes its slot of the
        // arrival formation (0x007A426A, `PlaceInPartyFormation` 0x006AA440).
        (JUMP_TO_LOCATION, _) => crate::game::party::follow::place_near_controlled_in_formation(cx.f, object, target), // 0x007A426A in JumpToLocation (0x007A4100)
        _ => target,
    };
    let reach = super::jump_reach(kind);
    // Both executors call GetSafeLocation with creatureCheck 1 (0x007A4100 and JumpToObject's, DAOLib dev/PATHFINDING.md
    // section 8B): the spot is clear of the other creatures' discs, so a party sent to one waypoint stands apart, not stacked.
    // Read 2026-11-01 (paragon-agent-2, two readings): the segment test 0x0073D780 returns blocked where CreatureContactTest
    // 0x0073D570 answers false for a disc it crosses, and with its modes 0 (the trailing arguments here) it always does: any
    // disc blocks.
    let probe = cx.f.safe_probe(object, true);
    // The walk grid held is the creature's area's: a location in another area has none here to ask.
    let same_area = jump_area.is_none_or(|a| cx.f.world.get(object).is_some_and(|o| o.area == a));
    let target = match cx.grid.as_deref().filter(|_| same_area) {
        Some(g) => {
            // Reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178, pushed
            // 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0 (`push 0` at
            // 0x007A3F20). DAOLib PATHFINDING.md a91beef.
            let reachable = super::jump_reachable(command);
            match host.jump_spot(g, target, reach, reachable, &probe) {
                Some(spot) => spot,
                None => {
                    // GetSafeLocation answered other than 1 (`JNZ` 0x007A42A4 to 0x007A436C): the movement path is cleared
                    // (`MovementPath::Clear` 0x00A62F30 on `Movement`, no stop requested) and the sub-action answers -1.
                    if kind == JUMP_TO_LOCATION {
                        host.parts().1.clear_path();
                    }
                    cx.f.world.complete(object, crate::game::combat::attack::FAILED);
                    return;
                }
            }
        }
        None => target,
    };
    // The safe spot found (GetSafeLocation answered 1: 0x007A3F40 in JumpToObject 0x007A3C80, 0x007A42A1 in JumpToLocation
    // 0x007A4100), the creature's sync effects end before it is placed (`EffectsHolder::RemoveSyncEffects` 0x007A0DC0, called at
    // 0x007A3F48 and 0x007A42AD on its holder +0x70).
    cx.f.remove_sync_effects(object);
    // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` (0x007A3F5B, 0x007A42C0) and `StopPartnerRate` (0x007A3F62,
    // 0x007A42C7), on the safe spot found (JumpToLocation's 0x007A42A4).
    crate::animation::sync_align::set_rate(cx.f.world, object, 0.0); // CALL 0x007C1690 at 0x007A42C0, 0x007A3F5B
    crate::animation::sync_align::stop_partner_rate(cx.f.world, object); // CALL 0x007C1EA0 at 0x007A42C7, 0x007A3F62
    // A location in another area (the creature's current area differing, 0x007A42F3): the creature is added to it through slot
    // 0xF8 (`SetLocation`, which carries the areas of effect it holds there), the orientation stored as it is (0x007A4359).
    // An object in another area (slot 0xA0 of the creature differing from the target's, 0x007A3F75): the same slot 0xF8 with
    // the spot alone (0x007A40C9), the orientation left. Left: the controlled creature's own jump there, an area-list
    // transition (`SetGameMode(9)` with the spot as its arrival point, 0x007A3FB0-0x007A4094), which the host's transition
    // (`World::area_transition`, an area and a waypoint by tag) cannot carry; it is moved as any other.
    if let Some(area) = jump_area
        && cx.f.world.get(object).is_some_and(|o| o.area != area)
    {
        let orientation = (kind == JUMP_TO_LOCATION)
            .then(|| command.location.map(|l| l.vector()))
            .flatten();
        cx.f.set_location(object, area, target, orientation);
        host.parts().1.stop_movement(true);
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    // The jump ends in SetPosition, whose snap (0x006B1790, placement.rs) moves the creature off a shape or another creature's
    // controller its capsule would overlap there.
    let target = cx.f.snap_placement(object, target);
    // SetPositionBase stores the place at once: the next creature's jump this frame (a party sent to one waypoint) reads it
    // among the creatures' discs. A jump to a location then stores the location's orientation vector as it is
    // (`CCObject::SetOrientation` at 0x007A4359 in `CSSubActionHandler::JumpToLocation` 0x007A4100), (0, 0, 0) for one never
    // set; the model takes its yaw (0x00A5CBE0).
    if kind == JUMP_TO_LOCATION
        && let Some(l) = command.location
    {
        face = Some(l.vector());
    }
    if let Some(o) = cx.f.world.get_mut(object) {
        o.position = target;
        match (kind, command.location, face) {
            (JUMP_TO_LOCATION, Some(l), _) => o.orientation = l.vector(),
            (_, _, Some(facing)) => o.orientation = facing,
            _ => {}
        }
    }
    if let Some(facing) = face {
        host.parts().1.orientation = facing;
    }
    host.place(target, face);
    // The jump commands re-attach the creature's own areas of effect (0x006B3070, DAOLib dev/script_commands/aoe.md): they are
    // set where it landed, as walking never does.
    cx.f.carry_attached(object);
    host.parts().1.stop_movement(true);
    cx.f.world.complete(object, SUCCESSFUL);
}
