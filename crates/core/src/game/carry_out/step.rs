//! A creature's step of its commands (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update`
//! 0x006BE4B0), at its turn in the world pass.
//!
//! What it is for the game: the owner's command under way is a list of small steps on the owner
//! ([`super::sub_actions`]); each update of the owner runs that list for the time the update covers. In order:
//! 1. nothing runs for an owner that is inactive or stands in an effect's pose (a dead one is stepped: its steps'
//!    handlers answer for it, the wait with -1);
//! 2. with no command under way (the world pass's head, `crate::scripting::events::end_finished_command`, has ended a
//!    command whose list emptied at an earlier step), the queue's head is started: its kind's start puts its steps on the
//!    list (`StartNextCommand` 0x0073C7D0, `CSCommandHandler::Start` 0x00742DA0, [`crate::world::World::start_next`]);
//! 3. the list is run from its front with the step's milliseconds ([`run_current_command`], `RunCurrentCommand`
//!    0x0073CB60): each step's handler by its kind ([`run_sub_action`], `CSSubActionHandler::Execute` 0x007A7300);
//! 4. a failure ends the command in this step with its answer as the result (`ClearCurrentCommand(answer, 1, 1, 0)`).
//!
//! An object that is no creature has the same step with no body ([`step_object_commands`]).
//!
//! The kinds' handlers are in this folder, a file a kind: the wait ([`wait`]), the draw or sheathe ([`sheathing`]), and,
//! for every other command, what the body's state ([`Carrying`]) carries out as one step of the list ([`carried`]): the
//! walks and their move update (`CSSubActionHandler::MoveUpdate` 0x007A9130), the turns (`TurnToward` 0x007A51F0), the
//! talk (12), the use (21), the jump (32, 33), the flight (47), the walk through places (52), the animation's steps (37,
//! [`play_animation`]), a deathblow's cast among them ([`deathblow`]), and an interaction's sync animation (53,
//! [`interact`]); an attack is the host's carrier ([`Outcome`]), as are the clips each plays.
//!
//! What the command asks of the creature's body (its clips, its root motion, its drawn place) and of the level (the use
//! spot's and the jump's searches, the rays) it asks of its [`CommandHost`]; the app answers with Bevy's players and the
//! install.

use crate::ai::move_update::PathContext;
use crate::ai::movement::Motion;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::carry_out::FlyClip;
use crate::game::carry_out::Resume;
use crate::game::carry_out::carrying::Carrying;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::approach_ranged::begin_move_to_object;
use crate::game::carry_out::step::approach_ranged::follow;
use crate::game::carry_out::step::deathblow::begin_deathblow;
use crate::game::carry_out::step::fly::begin_flight;
use crate::game::carry_out::step::interact::begin_interaction;
use crate::game::carry_out::step::interact::interaction;
use crate::game::carry_out::step::move_to_location::begin_move;
use crate::game::carry_out::step::move_to_location::retarget;
use crate::game::carry_out::step::move_to_location::set_off;
use crate::game::carry_out::step::move_to_location::walk;
use crate::game::carry_out::step::move_to_points::begin_points;
use crate::game::carry_out::step::play_animation::begin_animation;
use crate::game::carry_out::step::play_animation::step_animation;
use crate::game::carry_out::step::switch_weapon_sets::switch_weapon_sets_start;
use crate::game::carry_out::step::talk::begin_conversation;
use crate::game::carry_out::step::turn::begin_turn;
use crate::game::carry_out::step::use_object::begin_use;
use crate::game::carry_out::step::use_object::use_walk;
use crate::game::carry_out::sub_actions::{Answer, Entry, Runs, SubAction, run_current_command};
use crate::game::combat::attack::line_of_sight::SightRay;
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
use crate::game::commands::START_CONVERSATION;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::SWITCH_WEAPON_SETS;
use crate::game::commands::TURN;
use crate::game::commands::USE_ABILITY;
use crate::game::commands::USE_OBJECT;
use crate::game::commands::animation::Blend;
use crate::game::sync::Placement;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::placement::SafeProbe;
use crate::world::state::object::Object;

pub(super) mod approach_ranged;
pub(super) mod deathblow;
pub(super) mod fly;
pub(super) mod interact;
pub(super) mod jump;
pub(super) mod move_to_location;
pub(super) mod move_to_points;
pub(super) mod play_animation;
pub(super) mod sheathing;
pub(super) mod switch_weapon_sets;
pub(super) mod talk;
pub(super) mod turn;
pub(super) mod use_object;
pub(super) mod wait;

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
    /// Whether it stands in an effect's pose: nothing else is done until that ends.
    fn posed(&self) -> bool;
    /// Whether it has the combat movement tree's strafe leaves: only such a one takes a move target.
    fn strafes(&self) -> bool;
    /// The table speed of its gait now, metres a second (the table part of `GetSpeed` 0x00A63120): apr_base's
    /// `Game_CbtStrFSpeed` with a move target in combat, else `Game_RunSpeed` where its move runs and it has a run,
    /// else `Game_WalkSpeed`.
    fn table_speed(&self, in_combat: bool) -> f32;
    /// `HasAnimation` (0x00694E70): a node of the creature's trees for the row.
    fn has_clip(&self, row: i32) -> bool;
    /// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them; none where the creature has no clip for the row.
    fn fly_clip(&self, row: i32) -> Option<FlyClip>;
    /// `CCCreature::AnimationStepLength` (0x006957A0) of the row, seconds.
    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// The seconds of the clip of the creature's own node for the row (the entry `ModelAnimationTree::GetClipLength`
    /// 0x00813E60 reads over its trees, a Replacement's clip not counted); none where its trees have no such node.
    fn clip_seconds(&self, row: i32) -> Option<f32>;
    /// The seconds of the clip the creature plays for the row, its own node's or the one it was given in its place; none
    /// where it has no clip for the row.
    fn played_clip_seconds(&self, row: i32) -> Option<f32>;
    /// The row the creature shows (`CCObject::GetPlayingAnimation` 0x006956B0): that of its last play, 0 before the first.
    fn playing_row(&self) -> i32;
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
    /// A clip left as a command's end leaves it (`Commands::PlayAnimationEnd` 0x00746E80 stops none): a loop goes on, a
    /// one-shot runs to its end and hands on to what follows `row` in the animation table (`CCObject::
    /// OnAnimEventAnimationDone` 0x00696C50); `row` none: the row the creature shows.
    fn let_clip_run_out(&mut self, row: Option<i32>);
    /// The row's clip played, looping, at the commands' blend, where the creature has one.
    fn play_looping(&mut self, row: i32);
    /// The row's clip played at `blend`, looping or once (`CCCreature::Play` 0x006AA7E0), where the creature has one.
    fn play_row(&mut self, row: i32, blend: Blend, looping: bool);
    /// The row's clip, playing, given its placement (`ApplyAnimationPlacement` 0x007A3370): its root motion eased to the
    /// placement's target over `seconds`, the step's length.
    fn clip_placed(&mut self, row: i32, seconds: f32, placement: Placement);
    /// The row's clip played on another creature, the partner of this one's interaction, at `blend`, looping or once, and
    /// placed where a placement is given (`PlayClipWithPlacement` 0x007A6C10 on the partner, 0x007A7261); nothing where the
    /// partner has no clip for the row.
    fn play_on_partner(&mut self, partner: u32, row: i32, blend: Blend, looping: bool, placement: Option<Placement>);
    /// The clips of `row` and of what its TransitionTo leads on to made ready, where the creature's clips were not
    /// fetched with them: a deathblow's cast, known only when the blow starts.
    fn fetch_clips(&mut self, row: i32);
    /// What a deathblow's start reads of this creature's figure and of its `target`'s ([`deathblow::DeathblowFigures`]).
    fn deathblow_figures(&self, target: u32) -> deathblow::DeathblowFigures;
    /// The next draw of the body's own generator, for a pick the engine makes with `rand()` among a deathblow's rows.
    fn random(&mut self) -> u32;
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

/// The creature's command step (`CCObject::StepCommands` 0x0073D320) at its turn in the world pass, in the order the
/// file's head gives: the queue's head started when nothing is under way, the list run for the step's time, a failure
/// ended in the step. What it answers is whether the attack's carrier is to run now.
pub fn step_commands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Outcome {
    let object = cx.object;
    // The step runs only for an active object (its byte +0x2C5, `CMP byte ptr [ESI + 0x2c5], 0x0 / JZ 0x0073d44f`): one made
    // inactive earlier in its own update (its heartbeat's SetObjectActive) neither runs its sub-action nor begins the next
    // command, as the head's end of a finished one (`World::take_finished`) does not.
    if !cx.f.world.get(object).is_some_and(|o| o.active) {
        return Outcome::Done;
    }
    // In an effect's pose: nothing else is done until it ends.
    if host.posed() {
        return Outcome::Done;
    }
    let step_ms = whole_ms(cx.update_ms);
    let dead = cx.f.world.creature_dead(object);
    if cx.f.world.get(object).is_some_and(|o| o.current.is_none()) {
        // What the body still holds of a command cleared since its last step is let go first, and may take the step, as
        // the body's carriers did before the list (departure: the exe's clear lets go of everything inside the clear).
        if step_ms > 0
            && !dead
            && let Some(taken) = carry_on(cx, host)
        {
            return taken;
        }
        start_next(cx, host);
    }
    let mut runs = CreatureRuns {
        cx: &mut *cx,
        host: &mut *host,
        outcome: Outcome::Done,
    };
    let ran = run_current_command(&mut runs, object, step_ms);
    let mut outcome = runs.outcome;
    if let Answer::Failed(result) = ran {
        // `ClearCurrentCommand(answer, 1, 1, 0)` at 0x0073D436: the end is immediate.
        cx.f.world.complete(object, result);
    }
    // An attack the body still carries whose command a clear ended is let go by its carrier, which this step hands it
    // to after starting what comes next.
    if host.parts().0.attack.is_some() {
        outcome = Outcome::Attack;
    }
    outcome
}

/// The step of the commands of an object that is no creature, at the end of its update (`CCPlaceable::Update` 0x0074DA40,
/// `CCItem::Update` 0x00752B40, `CCTrigger::Update` 0x00798DB0, the area of effect's 0x007E4AF0, each calling
/// `StepCommands` 0x0073D320 last): for an active object, the queue's head started when nothing is under way, then the
/// list run for the object's timer step. Of the steps a start adds only the wait is carried out for such an object;
/// the starts that need a creature add nothing for it ([`crate::game::carry_out::sub_actions::adds_nothing`]), so their
/// command ends with success at the next step.
pub fn step_object_commands(world: &mut World, object: u32, update_ms: f32) {
    if !world.get(object).is_some_and(|o| o.active) {
        return;
    }
    if world.get(object).is_some_and(|o| o.current.is_none()) {
        world.start_next(object);
    }
    let mut runs = ObjectRuns {
        world: &mut *world,
        object,
    };
    if let Answer::Failed(result) = run_current_command(&mut runs, object, whole_ms(update_ms)) {
        world.complete(object, result);
    }
}

/// The runner's side for a creature: the step's context and body, and what the step answers its host.
struct CreatureRuns<'c, 'a, 'f, N> {
    cx: &'c mut StepCx<'a, 'f>,
    host: &'c mut dyn CommandHost<N>,
    outcome: Outcome,
}

impl<N> Runs for CreatureRuns<'_, '_, '_, N> {
    fn world(&mut self) -> &mut World {
        self.cx.f.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        run_sub_action(self.cx, self.host, entry, &mut self.outcome)
    }
}

/// The runner's side for an object that is no creature: the world alone.
struct ObjectRuns<'w> {
    world: &'w mut World,
    object: u32,
}

impl Runs for ObjectRuns<'_> {
    fn world(&mut self) -> &mut World {
        self.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        match entry.action {
            SubAction::Wait { ms } => wait::wait_answer(self.world, self.object, entry, ms),
            _ => Answer::GoingOn,
        }
    }
}

/// The step's milliseconds as the exe's timer gives them, whole (`ObjectTimer` +8, 0x006FA1D0).
fn whole_ms(update_ms: f32) -> i32 {
    update_ms.round() as i32
}

/// With nothing under way, the queue's head started (`StartNextCommand` 0x0073C7D0: the command made current and its
/// steps put on the list, [`crate::world::World::start_next`]); the commands ended before are ended on the body first
/// (`EndShared` 0x00746900, then the start), and a walk's run and the move's band and turn of the command before let go.
fn start_next<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    let (object, now) = (cx.object, cx.now);
    let started = cx.f.world.start_next(object).cloned();
    host.end_commands(cx.f.world, object);
    let Some(command) = started else { return };
    // Commands carried by the body's state are announced as they begin there ([`begin_carried`]).
    if cx
        .f
        .world
        .get(object)
        .and_then(|o| o.sub_actions.entries().first())
        .is_some_and(|e| matches!(e.action, SubAction::Carried { .. }))
    {
        return;
    }
    let (c, w) = host.parts();
    w.running = false;
    c.band = None;
    c.turned = false;
    announce(
        host,
        format!(
            "{now:.2} s: object {object} begins command {} {:?} {:?}",
            command.kind, command.ints, command.floats
        ),
    );
}

/// One step's handler by its kind (`CSSubActionHandler::Execute` 0x007A7300 calling the handler of the record's type), for
/// the runner ([`run_current_command`]).
fn run_sub_action<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    entry: &mut Entry,
    outcome: &mut Outcome,
) -> Answer {
    match entry.action {
        SubAction::Wait { ms } => wait::wait(cx, host, entry, ms),
        SubAction::DrawOrSheathe { ref mut begun } => sheathing::draw_or_sheathe(cx, host, begun),
        // The body's carriers do nothing for a dead creature, as before the list.
        SubAction::Carried { .. } if cx.f.world.creature_dead(cx.object) => Answer::GoingOn,
        SubAction::Carried { .. } => {
            *outcome = carried(cx, host);
            Answer::GoingOn
        }
    }
}

/// The run of a command's steps that the body's state carries out ([`SubAction::Carried`]): what is under way there goes
/// on, and with nothing under way the command is begun ([`begin_carried`]). Its answer is the carrier's: a success lets
/// the list go and a failure ends the command, each through [`crate::world::World::complete`]; the runner reads them.
fn carried<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Outcome {
    match carry_on(cx, host) {
        Some(outcome) => outcome,
        None => begin_carried(cx, host),
    }
}

/// What the body's state ([`Carrying`]) has under way, carried on for one step: none where it has nothing under way.
/// It also lets go of what a command cleared since left there (a walk stopped where it is, a talk not spoken).
fn carry_on<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let (object, now) = (cx.object, cx.now);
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
        return Some(Outcome::Done);
    }
    // S5: an attack under way goes on; one whose command a clear ended is handed to its carrier after the step.
    let current = current_id(cx.f.world, object);
    if host
        .parts()
        .0
        .attack
        .as_ref()
        .is_some_and(|a| Some(a.command) == current)
    {
        return Some(Outcome::Attack);
    }
    if let Some(outcome) = interaction(cx, host) {
        return Some(outcome);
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
                host.let_clip_run_out(None);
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
            return Some(Outcome::Done);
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
            return Some(Outcome::Done);
        }
    }
    if let Some(outcome) = follow(cx, host) {
        return Some(outcome);
    }
    if let Some(outcome) = use_walk(cx, host) {
        return Some(outcome);
    }
    // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath once an
    // update, the search keeping its ends): neither walking nor counting the standing until it answers ([`step_search`]). A
    // door opened meanwhile (the use before it, whose USE the door's script answers at the next update's event pass) is open
    // to it (#259, #263).
    if host.parts().0.searching.is_some() {
        step_search(cx, host);
        return Some(Outcome::Done);
    }
    if retarget(cx, host) {
        return Some(Outcome::Done);
    }
    // Out of a move, no standing is counted: the next move's count starts from nothing.
    let c = host.parts().0;
    if !c.moving {
        c.stall = crate::game::combat::melee_ring::Stall::default();
        c.follow = None;
    }
    if host.parts().0.moving && walk(cx, host, cx.update_ms) {
        return Some(Outcome::Done);
    }
    if let Some(until) = host.parts().0.until {
        if now < until {
            return Some(Outcome::Done);
        }
        let c = host.parts().0;
        c.until = None;
        if c.animation.is_some() {
            if !step_animation(cx, host) {
                return Some(Outcome::Done);
            }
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
    None
}

/// A carried command whose body's state has nothing under way begun by its kind (each `Commands::*Start` with its first
/// sub-action's first run folded in), or resumed from the sub-actions a load put back (the engine's restore calls no
/// start handler, 0x00747100; DAOLib dev/SAVES.md :92). The commands ended before are ended on the body first (`EndShared`
/// 0x00746900). A command whose begin leaves the body's state with nothing under way is begun again at its next run, as
/// its handler's own runs are in the exe.
fn begin_carried<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Outcome {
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
    let next = cx.f.world.under_way(object).cloned();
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
            begin_turn(cx, host, &command);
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
        crate::game::commands::DEATHBLOW => {
            begin_deathblow(cx, host, &command);
            Outcome::Done
        }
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

/// The other commands: a use of an object, a move to an object, a move or a jump.
fn begin_other<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let object = cx.object;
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
    // A kind with no code here ends with -1 (a departure: the exe's default start, `DefaultStart` 0x007425A0, adds
    // nothing and the command ends with success; no script can make these kinds).
    cx.f.world.complete(object, crate::game::combat::attack::FAILED);
}
