//! A creature's step of its commands (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update`
//! 0x006BE4B0), at its turn in the world pass.
//!
//! What it is for the game: the owner's command under way is a list of small steps on the owner
//! ([`super::sub_actions`]); each update of the owner runs that list for the time the update covers. In order:
//! 1. nothing runs for an owner that is inactive or stands in an effect's pose (a dead one is stepped: its steps'
//!    handlers answer for it, the wait with -1);
//! 2. with no command under way (the world pass's head, `crate::scripting::events::end_finished_command`, has ended a
//!    command whose list emptied at an earlier step), the queue's head is started: its kind's start puts its steps on
//!    the list (`StartNextCommand` 0x0073C7D0, `CSCommandHandler::Start` 0x00742DA0,
//!    [`crate::world::World::start_next`]);
//! 3. the list is run from its front with the step's milliseconds ([`run_current_command`], `RunCurrentCommand`
//!    0x0073CB60): each step's handler by its kind ([`run_sub_action`], `CSSubActionHandler::Execute` 0x007A7300);
//! 4. a failure ends the command in this step with its answer as the result (`ClearCurrentCommand(answer, 1, 1, 0)`).
//!
//! An object that is no creature has the same step with no body ([`step_object_commands`]).
//!
//! The kinds' handlers are in this folder, a file a kind: the wait ([`wait`]), the draw or sheathe ([`sheathing`]), the
//! walk to a place and the move update every walk runs ([`move_to_location`]), the walk to an object
//! ([`approach_ranged`]), the walk to a use spot and the use ([`use_object`]), the walk through places
//! ([`move_to_points`]), the turns ([`turn`]), the talk ([`talk`]), an interaction's sync animation ([`interact`]), a
//! clip played and a tree changed ([`play_animation`]), the flight ([`fly`]), the jumps ([`jump`]) and the weapon
//! switch ([`switch_weapon_sets`]), an attack's steps ([`attack`]) and a use of an ability's ([`use_ability`]); the
//! starts that read the body or the scripts' functions run as the command starts ([`start_next`]): a deathblow's adds
//! its cast's play ([`deathblow`]), an attack's and a use's their first steps.
//!
//! What the command asks of the creature's body (its clips, its root motion, its drawn place) and of the level (the use
//! spot's and the jump's searches, the rays) it asks of its [`CommandHost`], an attack's and a use's own questions of
//! their hosts within it ([`CommandHost::attacking`], [`CommandHost::using`]); the app answers with Bevy's players and
//! the install.

use crate::ai::move_update::PathContext;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::Game;
use crate::game::approach;
use crate::game::carry_out::FlyClip;
use crate::game::carry_out::carrying::Carrying;
use crate::game::carry_out::step::deathblow::begin_deathblow;
use crate::game::carry_out::sub_actions::{Answer, Entry, Runs, SubAction, run_current_command};
use crate::game::cast::use_ability::UseHost;
use crate::game::combat::attack::line_of_sight::SightRay;
use crate::game::commands::CommandData;
use crate::game::commands::DEATHBLOW;
use crate::game::commands::USE_ABILITY;
use crate::game::data_arrays::DataArrays;
use crate::game::swing::carry_out::AttackHost;
use crate::math::Vec3;
use crate::world::World;
use crate::world::placement::SafeProbe;

pub(super) mod approach_ranged;
pub(super) mod attack;
pub(super) mod deathblow;
pub(super) mod fly;
pub(super) mod interact;
pub(super) mod jump;
pub(super) mod move_to_location;
pub(super) mod move_to_points;
mod play_animation;
pub(super) mod sheathing;
pub(super) mod switch_weapon_sets;
pub(super) mod talk;
pub(super) mod turn;
pub(super) mod use_ability;
pub(super) mod use_object;
pub(super) mod wait;

/// What the creature's update hands the command step: the game (the world, the install's tables and scripts), the
/// area's path context, the creature, the creatures' clock (seconds), the frame's milliseconds and the creature's own.
/// The walk grid is the world's, asked of it where a step reads or writes it ([`World::walk_grid_of`]), so a stamp a
/// script makes inside the step is read by what follows it.
pub struct StepCx<'a, 'f> {
    pub game: &'a mut Game<'f>,
    pub ctx: PathContext<'a>,
    pub object: u32,
    pub now: f32,
    pub frame_ms: f32,
    /// The milliseconds since the creature's last update (ObjectTimer +8, 0x006FA1D0: [`World::update_ms`]).
    pub update_ms: f32,
}

impl StepCx<'_, '_> {
    /// CCCreature::StopMovement places the obstacle before the next command can query the grid
    /// (0x006A9455). The command owns the walker, so use its state here and consume the pending placement.
    pub(super) fn stop_movement<N>(&mut self, controller: &mut MovementController<N>, request_stop: bool) {
        controller.stop_movement(request_stop);
        crate::ai::movement::creature_stamps::place_current_obstacle(
            self.game.world,
            self.game.tables,
            self.object,
            Some(controller.motion),
        );
        controller.obstacle_due = false;
    }

    pub(super) fn current(&self) -> Option<&CommandData> {
        self.game.world.orders(self.object)?.current.as_ref()
    }

    /// Both melee (0x007AA6A8) and ranged (0x007AA312) arm the creature's timer only for a positive float 5.
    fn start_approach_timer(&mut self, timeout: Option<f32>) {
        if let Some(seconds) = timeout
            && let Some(creature) = self.game.world.creature_mut(self.object)
        {
            creature.timers.approach = approach::Approach::new(seconds);
        }
    }

    /// `ApproachTargetValid` (0x007A59C0) for a ranged or melee walk.
    fn approach_position(&self, target: u32, allow_dead: bool, away: f32) -> Option<Vec3> {
        let world = &*self.game.world;
        let place = world.place(target)?;
        let gone = approach::target_gone(
            world.is_dead(target),
            allow_dead,
            Some(place.area) != world.place(self.object).map(|o| o.area),
            target == self.object,
            away,
        );
        (!gone).then_some(place.position)
    }
}

/// What a command's step asks of the creature's body and the level about it: the app's answer with Bevy's players, the
/// install and the physics scene.
pub trait CommandHost<N> {
    /// The command's state and the creature's movement controller.
    fn parts(&self) -> (&Carrying, &MovementController<N>);
    /// Edit each part independently so only writes are sent back to the creature.
    fn carrying_mut(&mut self) -> &mut Carrying;
    fn controller_mut(&mut self) -> &mut MovementController<N>;
    /// Where the creature is drawn.
    fn here(&self) -> Vec3;
    /// The way its drawing faces (its turn's y axis).
    fn forward(&self) -> Vec3;
    /// Whether it stands in an effect's pose: nothing else is done until that ends.
    fn posed(&self, world: &World) -> bool;
    /// Whether it has the combat movement tree's strafe leaves: only such a one takes a move target.
    fn strafes(&self) -> bool;
    /// Whether the movement controller's combat-speed flag is set (`MovementController::SetCombatSpeed` 0x00A631D0,
    /// +0xF9, set with the combat trees by `CCCreature::SetCombatTrees` 0x006A7F30): `GetSpeed` (0x00A63120) and
    /// `SlopeFactor` (0x00A63450) read this flag rather than `CCCreature::IsInCombat`.
    fn combat_speed(&self, world: &World) -> bool;
    /// `HasAnimation` (0x00694E70): a node of the creature's trees for the row.
    fn has_clip(&self, world: &World, row: i32) -> bool;
    /// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them; none where the creature has no clip
    /// for the row.
    fn fly_clip(&self, world: &World, row: i32) -> Option<FlyClip>;
    /// The row's step length in seconds, which the host answers with the one step length it times every step by
    /// (`CCObject::AnimationStepLength` 0x006957A0: [`crate::animation::animation_step_length`] over the creature's
    /// own rows, the engine's one builder `stepping::step_length_ms`).
    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// The seconds of the clip of the creature's own node for the row (the entry `ModelAnimationTree::GetClipLength`
    /// 0x00813E60 reads over its trees, a Replacement's clip not counted); none where its trees have no such node.
    fn clip_seconds(&self, world: &World, row: i32) -> Option<f32>;
    /// The row the creature shows (`CCObject::GetPlayingAnimation` 0x006956B0): that of its last play, 0 before the
    /// first.
    fn playing_row(&self, world: &World) -> i32;
    /// What is left of the stop clip's travel (`MovementController::StopClipTravelLeft` 0x00A636B0).
    fn stop_left(&self, world: &World, object: u32) -> f32;
    /// The placeable's use spot (`CCPlaceable::GetUseSpot` 0x0074F240) for a user at `user` of that personal space and
    /// eye height; `retry` its 5th argument; `probe` the user's, for IsLocationSafe's ray in its GetSafeLocation calls.
    /// None where its melee ring has no room. `target` is the placeable's id in `world`, whose place, model state,
    /// local variables and placeable's part the spot reads.
    fn use_spot(
        &self,
        grid: &WalkGrid,
        world: &World,
        target: u32,
        user: Vec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
        probe: &SafeProbe,
    ) -> Option<Vec3>;
    /// `Combat::LineOfSight` (0x0067C750) along `ray`, `target` ignored; clear where the level has no collision.
    fn sees(&self, ray: Option<SightRay>, target: u32) -> bool;
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    fn views(&self, world: &World, a: u32, b: u32) -> bool;

    /// A move's cycle where the controller is moving already (a move retargeted, a path found again).
    fn begin_move(&mut self, world: &mut World);
    /// Part of `CSSubActionHandler::SetWeaponState` (0x007A4F90), the host's: the handler with its overlay set, as a
    /// walk's first run calls it with its int 2, `mode` ([`crate::game::performing::weapon_state_wanted`]: 0 nothing,
    /// 2 sheathes, any other draws): weapons not as asked are drawn or sheathed over the legs' clip, as asked only the
    /// combat trees follow.
    fn set_weapon_state(&mut self, world: &mut World, object: u32, mode: i32);
    /// Apply the attacker's pending animation trees before the cast asks for its clip and duration.
    fn apply_cast_trees(&mut self, world: &mut World);
    /// What a deathblow's start reads of this creature's figure and of its `target`'s
    /// ([`deathblow::DeathblowFigures`]).
    fn deathblow_figures(&self, target: u32) -> deathblow::DeathblowFigures;
    /// Sub-action 48 (`CSSubActionHandler::DrawOrSheathe` 0x007A26E0) reads its own request.
    /// Returns the clip's duration in seconds or none when the step finishes immediately.
    fn sheathing(&mut self, world: &mut World, object: u32, request: &DataArrays) -> Option<f32>;
    /// The ended commands' shared end (`Commands::EndShared` 0x00746900) on the body.
    fn end_commands(&mut self, world: &mut World, object: u32);
    /// An attack's questions of the body and the scene ([`AttackHost`]) answered within `run`, with the creatures'
    /// clock and the creature's milliseconds.
    fn attacking(
        &mut self,
        game: &mut Game<'_>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut Game<'_>, &mut dyn AttackHost),
    );
    /// A use of an ability's questions of the body and the scene ([`UseHost`]) answered within `run`, as
    /// [`Self::attacking`].
    fn using(&mut self, game: &mut Game<'_>, now: f32, ms: f32, run: &mut dyn FnMut(&mut Game<'_>, &mut dyn UseHost));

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

/// The creature's command step (`CCObject::StepCommands` 0x0073D320) at its turn in the world pass, in the order the
/// file's head gives: the queue's head started when nothing is under way, the list run for the step's time, a failure
/// ended in the step.
pub fn step_commands<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    let object = cx.object;
    // The step runs only for an active object (its byte +0x2C5, `CMP byte ptr [ESI + 0x2c5], 0x0 / JZ 0x0073d44f`): one
    // made inactive earlier in its own update (its heartbeat's SetObjectActive) neither runs its sub-action nor begins
    // the next command, as the head's end of a finished one (`World::take_finished`) does not.
    if !cx.game.world.activity(object).is_some_and(|o| o.active) {
        return;
    }
    // In an effect's pose: nothing else is done until it ends.
    if host.posed(cx.game.world) && !crate::game::effects::animation::executing_effect(cx.game.world, object) {
        return;
    }
    let step_ms = cx.update_ms as i32;
    if cx.game.world.orders(object).is_some_and(|o| o.current.is_none()) {
        start_next(cx, host);
    }
    let mut runs = CreatureRuns {
        cx: &mut *cx,
        host: &mut *host,
    };
    if let Answer::Failed(result) = run_current_command(&mut runs, object, step_ms) {
        // `ClearCurrentCommand(answer, 1, 1, 0)` at 0x0073D436: the end is immediate.
        let tables = cx.game.tables;
        cx.game.world.complete(tables, object, result);
    }
}

/// The command step without a body, at the end of the object's update (`CCPlaceable::Update`
/// 0x0074DA40, `CCItem::Update` 0x00752B40, `CCTrigger::Update` 0x00798DB0, the area of effect's 0x007E4AF0, each
/// calling `StepCommands` 0x0073D320 last): for an active object, the queue's head started when nothing is under way,
/// then the list run for the object's timer step. Also runs a creature's timer or ongoing effect while it has no drawing.
pub fn step_object_commands(game: &mut Game<'_>, object: u32, update_ms: f32) {
    if !game.world.activity(object).is_some_and(|o| o.active) {
        return;
    }
    if game.world.orders(object).is_some_and(|o| o.current.is_none()) {
        game.world.start_next(object, game.tables);
    }
    let mut runs = ObjectRuns { game, object };
    if let Answer::Failed(result) = run_current_command(&mut runs, object, update_ms as i32) {
        game.world.complete(game.tables, object, result);
    }
}

/// The runner's side for a creature: the step's context and body, and what the step answers its host.
struct CreatureRuns<'c, 'a, 'f, N> {
    cx: &'c mut StepCx<'a, 'f>,
    host: &'c mut dyn CommandHost<N>,
}

impl<N> Runs for CreatureRuns<'_, '_, '_, N> {
    fn world(&mut self) -> &mut World {
        self.cx.game.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        run_sub_action(self.cx, self.host, entry)
    }
}

/// The runner's side for an object with no creature body.
struct ObjectRuns<'w, 'g> {
    game: &'w mut Game<'g>,
    object: u32,
}

impl Runs for ObjectRuns<'_, '_> {
    fn world(&mut self) -> &mut World {
        self.game.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        match entry.action {
            SubAction::Wait { ms } => wait::wait_answer(self.game.world, self.object, entry, ms),
            SubAction::UseObject { target, action } => {
                use_object::use_placeable::<()>(self.game, self.object, target, action, None)
            }
            SubAction::PlayAnimation(ref mut step) => {
                play_animation::run_object(self.game, self.object, step, entry.spent_ms, &mut entry.length_ms)
            }
            SubAction::Turn(ref mut turning) => turn::run_object(self.game, self.object, turning),
            SubAction::AimWait => Answer::Failed(crate::game::commands::INVALID_DATA),
            SubAction::ApplyTree(_) | SubAction::Unsupported { .. } => {
                Answer::Failed(crate::game::combat::attack::FAILED)
            }
            SubAction::ExecuteEffect { .. } => run_effect(self.game, self.object, entry),
            _ => Answer::GoingOn,
        }
    }
}

/// With nothing under way, the queue's head started (`StartNextCommand` 0x0073C7D0: the command made current and its
/// steps put on the list, [`crate::world::World::start_next`]); the walker given the shared ends of the commands ended
/// before (`EndShared` 0x00746900's stop, [`CommandHost::end_commands`]) before the start is carried out. The starts
/// that read the body or the scripts' functions run here: a deathblow's ([`begin_deathblow`])
/// and a use's ([`use_ability::use_start`]).
fn start_next<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    let (object, now) = (cx.object, cx.now);
    cx.game.world.start_next(object, cx.game.tables);
    host.end_commands(cx.game.world, object);
    let Some(command) = cx.current() else {
        return;
    };
    // #34, #277: run or walked is decided as each walk's path comes (`runs`); until then it walks.
    if host.parts().1.running {
        host.controller_mut().running = false;
    }
    // A use announces itself as its checks run ([`crate::game::cast::use_ability::Casting::begin`]).
    if command.kind != USE_ABILITY {
        announce(
            host,
            format!(
                "{now:.2} s: object {object} begins command {} {:?} {:?}",
                command.kind, command.ints, command.floats
            ),
        );
    }
    match command.kind {
        DEATHBLOW => {
            let target = command.object(0);
            let script_type = command.int(0);
            begin_deathblow(cx, host, target, script_type);
        }
        USE_ABILITY => {
            let command = command.clone();
            cx.game
                .world
                .mod_core_events_mut()
                .push_spell_cast(crate::modding::SpellCastRecord {
                    caster: object,
                    ability: command.get_integer(0),
                    target: command
                        .objects
                        .first()
                        .copied()
                        .filter(|&id| id != crate::scripting::value::OBJECT_INVALID),
                    location: command.location().map(|loc| loc.position),
                });
            use_ability::use_start(cx, host, &command);
        }
        _ => {}
    }
}

/// One step's handler by its kind (`CSSubActionHandler::Execute` 0x007A7300 calling the handler of the record's type,
/// and `CSSubActionHandler::CommandStep` 0x007A1E40 its step table by the record's int 0), for the runner
/// ([`run_current_command`]). Dispatch performs no blanket death gate; each handler enforces its own check (Drive
/// fails with -3 before checking movement restrictions, 0x007A8C20; Wait and Turn check `ForScript_IsDead` / `IsDead`).
fn run_sub_action<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry) -> Answer {
    if let SubAction::Wait { ms } = entry.action {
        return wait::wait(cx, host, entry, ms);
    }
    if let SubAction::Resume { kind } = entry.action
        && !use_ability::resume(cx, entry, kind)
    {
        return Answer::Done;
    }
    let dead = cx.game.world.creature_dead(cx.object);
    let spent_ms = entry.spent_ms;
    match &mut entry.action {
        SubAction::DrawOrSheathe { begun } => {
            sheathing::draw_or_sheathe(cx, host, begun, &entry.record.data, spent_ms, &mut entry.length_ms)
        }
        SubAction::Unsupported { .. } => Answer::Failed(crate::game::combat::attack::FAILED),
        SubAction::Strike(_) | SubAction::AimWait => attack::run(cx, host, entry),
        // The jumps refuse a dead owner themselves (-3 for an object's, 0x007A3CFB; -1 for a location's, 0x007A41A5).
        SubAction::JumpToObject | SubAction::JumpToLocation => jump::run(cx, host),
        SubAction::Drive if dead => Answer::Failed(crate::game::commands::INVALID_DATA),
        SubAction::Drive => crate::ai::drive::drive(cx, host, &mut entry.record.data),
        SubAction::ExecuteEffect { .. } => run_effect(cx.game, cx.object, entry),
        SubAction::AttackPrepare(_) | SubAction::AttackTurn { .. } => attack::run(cx, host, entry),
        SubAction::Use(_) => use_ability::run(cx, host, entry),
        SubAction::Resume { .. } => unreachable!("a resumed use's step is its use's step above"),
        SubAction::MoveToLocation(step) => move_to_location::run(cx, host, step),
        SubAction::ApproachRanged(step) => approach_ranged::run(cx, host, step),
        SubAction::ApproachMelee(step) => use_object::approach(cx, host, step),
        SubAction::UseObject { target, action } => {
            use_object::use_placeable(cx.game, cx.object, *target, *action, Some(host))
        }
        SubAction::MoveToMultiLocations(walk) => move_to_points::run(cx, host, walk),
        SubAction::Turn(turning) => turn::run(cx, host, turning),
        SubAction::Talk { target, waited } => talk::run(cx, host, *target, waited),
        SubAction::InteractWithObject => interact::run(cx, host, entry),
        SubAction::PlayAnimation(step) => play_animation::run(cx, host, step, spent_ms, &mut entry.length_ms),
        SubAction::ApplyTree(order) => play_animation::apply_tree(cx, host, order),
        SubAction::RemoveTemporaryTrees => play_animation::remove_temporary_trees(cx, host),
        SubAction::Fly => fly::run(cx, host),
        SubAction::SwitchWeaponSet { set } => switch_weapon_sets::switch_weapon_set(cx, host, *set),
        SubAction::CountedDown { .. } => counted_down(cx, host, entry.length_ms - spent_ms),
        SubAction::Wait { .. } => unreachable!("the wait is run above"),
    }
}

/// Part of `CSSubActionHandler::ExecuteEffect` (0x007AAC10). A creature can lose its drawing while
/// its way out is still running. Its command keeps the same record and clock with or without a body.
fn run_effect(game: &mut Game<'_>, object: u32, entry: &mut Entry) -> Answer {
    use crate::game::effects::animation::{effect_exit_step, run_death, shows_an_effect};
    if run_death(game, object, entry) || game.world.creature_dead(object) {
        return Answer::GoingOn;
    }
    let done = if let SubAction::ExecuteEffect { kept: Some(step) } = &mut entry.action {
        step.elapsed_ms = entry.spent_ms;
        let done = effect_exit_step(game.world, game.tables, object, step);
        entry.length_ms = step.length_ms;
        done
    } else {
        !shows_an_effect(game.world, object)
    };
    if done { Answer::Done } else { Answer::GoingOn }
}

/// A shot, turn attack or legacy cast already set up at load ([`SubAction::CountedDown`]): done once nothing is left of its length,
/// no clip played again, as the exe's (DAOLib dev/SAVES.md :98).
fn counted_down<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, left_ms: i32) -> Answer {
    if left_ms > 0 {
        return Answer::GoingOn;
    }
    let (object, now) = (cx.object, cx.now);
    announce(host, format!("{now:.2} s: object {object} completes its command"));
    Answer::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carry_out::tests::Bare;
    use crate::world::properties::TreeOrder;
    use crate::world::state::object::ObjectType;

    /// `CSSubActionHandler::Execute` (0x007A7300) performs no blanket dead-creature stall; each sub-action enforces
    /// its own check (`Drive` fails `-3`, while tree and weapon-set sub-actions complete instead of wedging).
    #[test]
    fn dead_creature_does_not_stall_on_non_death_gated_sub_actions() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, true);
        let mut host = Bare::default();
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
        let mut apply = Entry::giving_way(SubAction::ApplyTree(TreeOrder::Apply {
            kind: 1,
            name: "t".into(),
        }));
        assert_eq!(run_sub_action(&mut cx, &mut host, &mut apply), Answer::Done);

        let mut switch = Entry::giving_way(SubAction::SwitchWeaponSet { set: 1 });
        assert_eq!(run_sub_action(&mut cx, &mut host, &mut switch), Answer::Done);

        let mut drive = Entry::giving_way(SubAction::Drive);
        assert_eq!(
            run_sub_action(&mut cx, &mut host, &mut drive),
            Answer::Failed(crate::game::commands::INVALID_DATA)
        );
    }
}
