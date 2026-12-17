//! The command chain's requirements (the commands as the exe has them, GOG 1.05), each the description of the one test
//! that checks it, a file a mechanism under `contract_tests/`: the queue and its clears (`queueing`), the owner's step,
//! a command's end and its COMMAND_COMPLETE (`step`), what each command's start and sub-actions do (`starts`, `walks`,
//! `animations`), the script commands that make and read a command (`command_data`), and a save of the queue and the
//! command under way (`saves`). The event structures and listeners these files' script commands handle are scripting's
//! (scripting/contract_tests: event.rs, delivery.rs, listeners.rs). A test changes the owner as a script does (the
//! script commands), as the world's update does (the owner's step, [`Stage::frame`]), as the player does (a player's
//! command) or as a load does, and reads what a script reads, an event a script hears or a save writes.
//!
//! Each requirement is in the crate's form ([contract tests](crate#contract-tests)). Here `at the next update` is the
//! owner's next step.
//!
//! The owner's body is the bare one of the command step's own tests ([`Bare`]: no level), and an attack's carrier is
//! run as the app's performer runs it ([`Stage::frame`]): those two calls are the steps the app holds. A creature the
//! test animates ([`Stage::animate`]) walks as a drawn one: the client pass updates its movement controller with the
//! stage's movement clips ([`StageClips`]: a stop clip whose root motion carries it) and places it, as the app's walk
//! does.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! The queue and its clears:
//! 1. `World::add_command`, Paragon's engine path beside `queue_command`, runs a player's command's
//!    PLAYER_COMMAND_ADDED and applies no add behaviour; the exe has the one path `CCObject::QueueCommand` 0x0073CD10.
//!    Only the event is asked of it until the two paths are one.
//! 2. (Settled: `World::clear_all_commands` is `ForScript_ClearAllCommands(1, 1)`, which keeps queued static
//!    commands, 0x0073C930: 0x0073C985, 0x0073C9BE.)
//!
//! The step and the end:
//! 3. For a step's end, COMMAND_COMPLETE runs before the creature's stop, ring release and record resets (0x00743EFA
//!    before 0x00746A0C); the requirement asks the event inside the end and the resets done when it returns, not their
//!    order: no script command reads the ring's claim or the records inside the event.
//! 4. The time a creature's first step is told after it was inactive: `CCCreature::Update` 0x006BE4B0 returns at
//!    0x006BE4D9 before the timer's step at 0x006BE58D, as for a dialogue's participant; asked for the participant
//!    alone until `ObjectTimer::Update` 0x006FA1D0 is read against `SetActive` 0x006B5D90.
//!
//! The script commands of a command:
//! 5. `CommandMoveToMultiLocations` (0x00673280) leaves int 1 at 0; Paragon puts the first place there too, so
//!    GetCommandInt(c, 1) and a save's int 1 hold it.
//! 6. A location with the empty orientation: `CommandMoveToLocation` (0x0066F1D2), `CommandFly` (0x0066F6DF) and
//!    `CommandJumpToLocation` (0x0067010E) write vector 1 as it is; `CommandData::to_saved` drops a (0, 0, 0) vector 1,
//!    the mark of a click's move.
//! 8. SetCommandFloat on a wait or an animation: the exe keeps the float (`CDataArrays::SetFloat` 0x00A5B7D0) and
//!    GetCommandFloat reads it; Paragon drops it.
//! 9. SetCommandFloat and SetCommandObject with an index below -1: the exe asks its vector for index + 1 unsigned
//!    (0x00A5B84B, 0x00A5B9CB); Paragon clears the list as for -1. Open until the exe's failure path is read to its
//!    end.
//!
//! The starts and sub-actions:
//! 10. A play whose lead reaches past its first clip (an engine-made or loaded PlayAnimation): Paragon's set-up falls
//!     through and asks only the next clip; the exe's set-up plays the first clip in the flag-0 branch of 0x007A4390
//!     before the next clip's play at 0x007A47CB. The same for a loop asked 0 times.
//! 11. A pose changed while an interaction's Enter plays: Paragon plays the pose phase twice after Enter (the asked
//!     pose, then again as a changed pose); the exe compares the bag's ints with the creature's +0xC74/+0xC78 only in
//!     the pose phase (0x007A6EA0), and which clip its first pose run plays is not settled.
//! 12. An interaction's walk to its spot and turn, and a talk's walk to its spot and turn to the target
//!     (`Commands::InteractStart` 0x00743690; `StartConversationStart` 0x007452A0, 0x00745512..0x007455A9), are asked
//!     as the start's choice, not walked at the stage.
//! 13. The use's line of sight is the host's ray (`Combat::LineOfSight` 0x0067C750); its requirement takes it as given.
//! 14. The draw a weapon-set switch adds with weapons drawn is uninterruptible (`SwitchWeaponSetsStart` 0x00743570,
//!     0x0074364B); no requirement clears softly between the switch and the draw's end.
//! 15. A hard stop from outside the command (`MovementController::HardStop` 0x00A63AF0) keeps the walker's path in the
//!     exe; Paragon drops it and the walk searches afresh. The requirement asks what both share: the walker arrives
//!     with success.
//! 16. A dead owner's steps other than its wait, its draw or sheathe and its swing answer 0 in Paragon
//!     (`run_sub_action`, carry_out/step.rs), so a dead owner's jump to a location stays under way where
//!     `JumpToLocation` 0x007A4100 fails it with -1 at 0x007A41A0.
//! 17. The deathblow's end beyond the controller's count (`DeathblowEnd` 0x00747360: the time scale, the camera's
//!     follow, the safe place) is not asked.
//!
//! Saves:
//! 18. A use of an ability saved under way and loaded is not asked; the exe resumes the list exactly
//!     (`CurrentActionQueue::Read` 0x00747100); settled by a requirement that saves a use mid-conjure and loads it.
//! 19. A wait loaded under way: the step at which it answers 1 is not pinned, until the loaded owner's first timer step
//!     (`ObjectTimer::Update` 0x006FA1D0) is read.
//! 20. Some walks' requirements read the owner's sub-action list (the walk's goal, band and countdown, the walk through
//!     places' mode), which is what a save writes (`SubAction::Write` 0x00743C70), not what a script reads; they go
//!     through a save and a load once the saves' requirements take every walk whole.
//!
//! Where the tests belong:
//! 21. `places` moved: the locations and facings to the world's requirements, the event structures and listeners to
//!     scripting's.
//! 22. Three tests in `commands/queue.rs` (`ApplyEffect` type 2, `PlayMissEvadeReaction`) are the effects' and
//!     combat's: left in place while those areas are reworked, to move to them after.

use crate::ai::movement::frame_step::{Frame, StopClip};
use crate::ai::movement::frame_update::MovementAnimation;
use crate::ai::movement::movement_controller::{MovementController, StandingTurn};
use crate::ai::movement::transition::{Held, Kind};
use crate::ai::movement::{MoveFlags, MoveInput};
use crate::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, hand_out_clip_events};
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::tests::Bare;
use crate::game::carry_out::{StepCx, step_commands};
use crate::game::combat::attack::tests_support::pending_turn_recorder;
use crate::game::commands::queue::queue_player_command;
use crate::game::commands::{
    ATTACK, CLEARED, COMMAND, COMMAND_COMPLETE, CommandData, EQUIP_ITEM, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION,
    MOVE_TO_OBJECT, PLAY_ANIMATION, PLAYER_COMMAND_ADDED, SHEATHING, START_CONVERSATION, SUCCESSFUL,
    SWITCH_WEAPON_SETS, TURN, USE_ABILITY, WAIT,
};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_ATTACK, COMMAND_EQUIP_ITEM,
    COMMAND_JUMP_TO_LOCATION, COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION, COMMAND_TURN,
    COMMAND_UNSHEATHE_WEAPONS, COMMAND_WAIT, GET_COMMAND_BY_INDEX, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE,
    GET_CURRENT_COMMAND, GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, GET_LOCAL_INT, GET_PREVIOUS_COMMAND,
    INT_TO_STRING, REMOVE_COMMAND, SET_LOCAL_INT,
};
use crate::scripting::events::{EventData, Scripts};
use crate::scripting::machine::{Machine, Op, Pair, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::test_support::{Tables, creature, set_health, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::resources::ClipEvents;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use Value::{Float as F, Int as I, Object as O};
use std::collections::HashMap;
use std::sync::Arc;

/// The scripts of a test, by name: one book, read by the stage's own calls and by the machine installed in its world.
#[derive(Default, Clone)]
pub(crate) struct Book(Arc<std::sync::Mutex<HashMap<String, Arc<Script>>>>);

impl Book {
    fn put(&self, name: String, script: Arc<Script>) {
        self.0
            .lock()
            .expect("no test panics with the book open")
            .insert(name, script);
    }
}

impl Scripts for Book {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0
            .lock()
            .expect("no test panics with the book open")
            .get(name)
            .cloned()
    }
}

/// The stage's book and tables as its world's script machine: what an event the world delivers now runs with (a
/// command's end, a player's command added), where the call that raised it was handed no scripts.
struct StageMachine {
    book: Book,
    data: Option<&'static (dyn Data + Sync)>,
}

impl crate::scripting::delivery::ScriptHost for StageMachine {
    fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
        run(
            &mut self.book.clone(),
            self.data.map_or(&crate::game::NO_TABLES as &dyn Data, |d| d),
        );
    }
}

/// The name of the script [`Stage::listen`] gives an object.
const RECORDER: &str = "recorder";
/// What the recorder adds to an event's type to name the local that counts the events of that type.
const COUNT_BASE: i32 = 1000;
/// The milliseconds of a frame where a test does not care.
pub(crate) const FRAME_MS: f32 = 50.0;

/// The command a value holds.
fn command_of(v: &Value) -> CommandData {
    match v {
        Value::Engine(Engine {
            kind: COMMAND,
            data: id,
        }) => match id.as_deref() {
            Some(EngineData::Command(c)) => c.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The call of script command `command` with `args` arguments.
pub(crate) fn action(command: u16, args: u8) -> Op {
    Op::Action { command, args }
}

/// `GetCurrentEvent()`.
fn event() -> Op {
    action(GET_CURRENT_EVENT, 0)
}

/// `SetLocalInt(OBJECT_SELF, name, value)`, the value and the name each left on the stack by their ops.
fn set_local(value: Vec<Op>, name: Vec<Op>) -> Vec<Op> {
    let mut ops = value;
    ops.extend(name);
    ops.push(Op::SelfObject);
    ops.push(action(SET_LOCAL_INT, 3));
    ops
}

/// The name of a constant local.
fn named(name: &str) -> Vec<Op> {
    vec![Op::Const(Value::String(name.into()))]
}

/// `GetCommandType(getter(OBJECT_SELF))`.
fn command_type_of(getter: u16) -> Vec<Op> {
    vec![Op::SelfObject, action(getter, 1), action(GET_COMMAND_TYPE, 1)]
}

/// `ops` run only for an event of `kind`.
pub(crate) fn on(kind: i32, ops: Vec<Op>) -> Vec<Op> {
    let skipped: u32 = ops.iter().map(Op::encoded_size).sum();
    let mut out = vec![
        event(),
        action(GET_EVENT_TYPE, 1),
        Op::Const(I(kind)),
        Op::Equal(Pair::IntInt),
        Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
    ];
    out.extend(ops);
    out
}

/// A script that records each event it is run for as locals of its object and then runs `tail`: the event's type as
/// "kind", its ints 0 and 1 as "i0" and "i1", its objects 0 and 1 as "o0" and "o1", its creator as "creator"
/// ([`pending_turn_recorder`]); how many events of type t it has had as the local named t + 1000; an event's int 1 as
/// the local named by its type; and, as the event runs, the type of the object's current command as "cur", of its
/// previous command as "prev" and its queue's size as "queued".
pub(crate) fn recorder(tail: Vec<Op>) -> Arc<Script> {
    let count_name = || {
        vec![
            event(),
            action(GET_EVENT_TYPE, 1),
            Op::Const(I(COUNT_BASE)),
            Op::Add(Pair::IntInt),
            action(INT_TO_STRING, 1),
        ]
    };
    let mut counted = count_name();
    counted.extend([
        Op::SelfObject,
        action(GET_LOCAL_INT, 2),
        Op::Const(I(1)),
        Op::Add(Pair::IntInt),
    ]);
    let mut ops = set_local(counted, count_name());
    ops.extend(set_local(
        vec![Op::Const(I(1)), event(), action(GET_EVENT_INTEGER, 2)],
        vec![event(), action(GET_EVENT_TYPE, 1), action(INT_TO_STRING, 1)],
    ));
    ops.extend(set_local(command_type_of(GET_CURRENT_COMMAND), named("cur")));
    ops.extend(set_local(command_type_of(GET_PREVIOUS_COMMAND), named("prev")));
    ops.extend(set_local(
        vec![Op::SelfObject, action(GET_COMMAND_QUEUE_SIZE, 1)],
        named("queued"),
    ));
    ops.extend(tail);
    pending_turn_recorder(ops)
}

/// What the clip events' hand-out asked of the creatures' bodies, in the order asked.
#[derive(Default)]
pub(crate) struct Heard {
    /// The nodes hidden (false) and shown (true), by object.
    pub(crate) nodes: Vec<(u32, String, bool)>,
    /// The evades asked: the attacker, then the target.
    pub(crate) evades: Vec<(u32, u32)>,
    /// The events the movement's animation was told.
    pub(crate) movement: Vec<ClipEvent>,
    /// The BlendStarts handed to the body: the object and the clip's file.
    pub(crate) blend_starts: Vec<(u32, String)>,
    /// What was asked, in order: "node", "head", "evade", "movement", "blend start".
    pub(crate) order: Vec<&'static str>,
    pub(crate) lines: Vec<String>,
}

impl ClipEventBody for Heard {
    fn current_ability_clip(&self, _: &crate::world::World, _: u32, _: &str) -> bool {
        true
    }
    fn show_node(&mut self, object: u32, node: &str, shown: bool) {
        self.order.push("node");
        self.nodes.push((object, node.to_owned(), shown));
    }
    /// The model has no head part's node: each part's walk ends at its first.
    fn set_head_node(&mut self, object: u32, node: &str, hidden: bool) -> bool {
        self.order.push("head");
        self.nodes.push((object, node.to_owned(), !hidden));
        false
    }
    fn evade(&mut self, attacker: u32, target: u32) {
        self.order.push("evade");
        self.evades.push((attacker, target));
    }
    fn movement_animation_hears(&mut self, event: &ClipEvent) {
        self.order.push("movement");
        self.movement.push(event.clone());
    }
    fn blend_start(&mut self, object: u32, clip: &str) {
        self.order.push("blend start");
        self.blend_starts.push((object, clip.to_owned()));
    }
    fn say(&mut self, line: String) {
        self.lines.push(line);
    }
}

/// The row of the stop clip a stage creature's loops name (`MvmtSetTransition`, event 25, which the walk and run cycles
/// raise each loop): `mov_stoprun`'s.
pub(crate) const STOP_ROW: i32 = 74;
/// How far the stage's stop clip carries a creature at its whole travel, metres; a quarter of it is the stop's guard
/// (`StopTriggerGuard` 0x00A6ACF0).
pub(crate) const STOP_TRAVEL: f32 = 1.0;
/// How long the stage's stop clip plays, milliseconds, and how much of that its root motion carries the creature: a
/// stop clip's travel is done before its settle, which plays on with the creature standing.
pub(crate) const STOP_CARRY_MS: i32 = 500;
pub(crate) const STOP_LENGTH_MS: i32 = 800;

/// The stop clip a stage creature plays: the way and length its root motion carries the creature, and how long it has
/// played.
#[derive(Clone, Copy, Debug)]
struct StopPlaying {
    carry: Vec3,
    played_ms: i32,
    /// Begun in this frame's update: its root motion holds the creature from the next frame.
    fresh: bool,
}

/// A drawn creature's movement animation as the stage plays it ([`MovementAnimation`]): no start or turn clips (its
/// walk and run cycles at once, a standing turn by the controller alone), and one stop clip, which its cycles name
/// while they play and whose root motion carries the creature [`STOP_TRAVEL`] at its whole, scaled to the distance the
/// stop begins with (`EnterStop` 0x00A6AD50: a quarter of it at least, the whole for no distance), over its first
/// [`STOP_CARRY_MS`] of [`STOP_LENGTH_MS`]. What the update asked of it is kept for the tests.
#[derive(Debug, Default)]
pub(crate) struct StageClips {
    stop: Option<StopPlaying>,
    /// The distances each stop clip was entered with, in order.
    pub(crate) stops: Vec<f32>,
    /// How many clips the controller let go of before they ran out.
    pub(crate) cleared: usize,
}

impl StageClips {
    /// The root motion of the stop clip held carries the creature by `ms` of its play (`CCObject::UpdateMovement`
    /// 0x00697C90, after the controller's update): the place it is carried to, where it carries the creature at all.
    fn carry(&mut self, from: Vec3, ms: i32) -> Option<Vec3> {
        let stop = self.stop.as_mut()?;
        if std::mem::take(&mut stop.fresh) {
            return None;
        }
        let carried_before = stop.played_ms.min(STOP_CARRY_MS);
        stop.played_ms += ms;
        let carried = stop.played_ms.min(STOP_CARRY_MS) - carried_before;
        Some(from + stop.carry * (carried as f32 / STOP_CARRY_MS as f32))
    }

    /// Whether the stop clip held is still playing (its Done not yet reached).
    fn plays_stop(&self) -> bool {
        self.stop.is_some_and(|s| s.played_ms < STOP_LENGTH_MS)
    }
}

impl StopClip for StageClips {
    /// The stop clip of [`STOP_ROW`], [`STOP_TRAVEL`] long.
    fn row_clip(&self, row: i32) -> Option<(Vec3, Option<Vec3>)> {
        (row == STOP_ROW).then_some((Vec3::new(STOP_TRAVEL, 0.0, 0.0), Some(Vec3::ZERO)))
    }
    fn root_clip(&self) -> Option<(Vec3, Option<Vec3>)> {
        None
    }
}

impl MovementAnimation<()> for StageClips {
    fn animated(&self) -> bool {
        true
    }
    fn measures_stop_clip(&self) -> bool {
        true
    }
    fn combat_tree(&self) -> bool {
        false
    }
    fn root_motion_clip_held(&self) -> bool {
        self.plays_stop()
    }
    fn played_ms(&self, _: &()) -> i32 {
        self.stop.map_or(0, |s| s.played_ms)
    }
    fn enter_start(&mut self, _: &mut MovementController<()>, _: f32, _: f32) -> Option<Held<()>> {
        None
    }
    fn enter_stop(&mut self, controller: &MovementController<()>, remaining: f32) -> Option<Held<()>> {
        /// The least share of its travel a stop clip is scaled to (`EnterStop` 0x00A6AD50).
        const LEAST_SCALE: f32 = 0.25;

        self.stops.push(remaining);
        if controller.anim.stop_row() != STOP_ROW {
            return None;
        }
        let scale = if remaining < 0.0 {
            1.0
        } else {
            (remaining / STOP_TRAVEL).max(LEAST_SCALE)
        };
        self.stop = Some(StopPlaying {
            carry: controller.orientation * (STOP_TRAVEL * scale),
            played_ms: 0,
            fresh: true,
        });
        Some(Held {
            kind: Kind::Stop,
            row: STOP_ROW,
            node: (),
        })
    }
    fn enter_turn_in_place(&mut self, _: &MovementController<()>, _: StandingTurn) -> Option<Held<()>> {
        None
    }
    fn clear_transition(&mut self, _: &Held<()>) {
        if self.plays_stop() {
            self.cleared += 1;
        }
        self.stop = None;
    }
    fn resume_loops(&mut self, _: &mut crate::ai::movement::anim_controller::MovementAnimController<()>, _: bool) {}
    fn enter_idle(&mut self) {
        self.stop = None;
    }
    /// The cycles name the stop clip while the controller moves on them.
    fn play_loops(&mut self, controller: &mut MovementController<()>, _: MoveInput, flags: MoveFlags, _: i32) {
        // The stage's loops are no rows of the loop lists: their event 25 names the stop in any mode (0x00A6C1CB).
        const STAGE_LOOP_ROW: i32 = 0;
        if flags.moves() {
            controller.anim.on_anim_event(
                crate::animation::clip_events::ClipEventKind::MovementSetTransition,
                "",
                |row| row == STAGE_LOOP_ROW,
                |_| STOP_ROW,
            );
        }
    }
}

/// The client pass's movement of each creature on its list that has movement clips (`ClientAIMaster::Update`
/// 0x0064A2D0 calls `CCCreature::AIUpdate` 0x006BD4D0, which calls `CCCreature::UpdateMovement` 0x006BB890 after the
/// creature's events), `ms` the frame: what the commands' ends asked of its controller since its last update (the
/// app's `apply_command_ends`, before its walk), then `UpdateMovement`: its in-the-way timer counted down
/// ([`Carrying::movement_tick`]), its controller's update with its clips, the creature faced and placed by the answer
/// where no clip's root motion holds it (with no capsule: the stage has no level), and last the root motion of the stop
/// clip held carrying it.
fn move_drawn(
    f: &mut crate::game::Game<'_>,
    bodies: &mut HashMap<u32, Bare>,
    clips: &mut HashMap<u32, StageClips>,
    ms: f32,
) {
    // The engine's apply_command_ends runs on every walker before the visible pass. An undrawn
    // creature has a movement controller too, even though the stage gives it no movement clips.
    for (&o, body) in bodies.iter_mut() {
        let ended = f.world.take_command_ends(o);
        if !ended.is_empty() {
            let (drop_walk, turn_end) = (ended.iter().any(|e| e.drop_walk), ended.iter().any(|e| e.turn_end));
            crate::game::end_shared::end_controller(&mut body.controller, drop_walk, turn_end);
        }
    }
    for o in f.world.visible_order().to_vec() {
        let (Some(body), Some(anim)) = (bodies.get_mut(&o), clips.get_mut(&o)) else {
            continue;
        };
        if f.world.creature_dead(o) {
            continue;
        }
        let whole_ms = crate::ai::movement::controller_ms(ms / 1000.0);
        body.carrying.movement_tick(&mut body.controller, whole_ms);
        let Some(at) = f.world.place(o).map(|c| c.position) else {
            continue;
        };
        let drawn = crate::world::objects::scene::controller_drawn(f.world, o);
        // The stop clip played out raises its Done, heard before the update (`DispatchAnimationEvents` 0x0069A600) by a
        // creature drawn (`MovementController::OnAnimEvent` 0x00A631F0).
        if anim.stop.is_some() && !anim.plays_stop() && crate::ai::movement::on_anim_event(f.world, o) {
            let done = crate::animation::clip_events::ClipEventKind::AnimationDone;
            body.controller
                .anim
                .on_anim_event(done, "", |row| row == STOP_ROW, |_| 0);
        }
        let combat_speed = body.combat_speed;
        let pace = body.controller.speed_column(combat_speed).map_or(0.0, |column| {
            crate::ai::movement::get_speed(f.world, f.tables, o, column)
        });
        let (updated, to) = {
            let functions = &*f;
            let target = body.controller.move_target;
            let aim = |from: Vec3| {
                target.map(|t| {
                    crate::ai::strafe::direction_to_target(
                        from,
                        crate::ai::strafe::aim_point(&*functions.world, t, from),
                    )
                })
            };
            let mut frame = Frame {
                ms: whole_ms,
                position: at,
                orientation: body.controller.orientation,
                ground_normal: Vec3::Z,
                pace,
                in_combat: combat_speed,
                drawn,
                aim: &aim,
            };
            let updated = body
                .controller
                .update(&mut frame, Some(&mut *anim as &mut dyn MovementAnimation<()>));
            (updated, frame.position)
        };
        let enabled = f.world.movement_enabled(o);
        if updated.moving || body.controller.is_moving(enabled, drawn) {
            f.world.set_moving(o, true);
        } else {
            f.world.set_moving(o, false);
            f.world.remove_move_direction(o);
        }
        let held = updated.clip_began || anim.root_motion_clip_held();
        if let Some(turned) = updated.turned.filter(|_| !held) {
            body.controller.orientation = turned;
            if let Some(c) = f.world.place_mut(o) {
                c.orientation = turned;
            }
        }
        let placed = if updated.places(held) {
            Some(to)
        } else {
            anim.carry(at, whole_ms)
        };
        if let Some(to) = placed {
            let stepped = (to - at).xy();
            if stepped.length_squared() > 0.0 {
                f.world.insert_move_direction(o, stepped);
            }
            crate::world::placement::set_position(f.world, f.tables, o, to, false);
        }
    }
}

/// A creature's command step (`CCObject::StepCommands` 0x0073D320) on its body, the creature's fighter the body an
/// attack's and a use's steps ask; a creature with no body takes none.
fn step_body(
    f: &mut crate::game::Game<'_>,
    bodies: &mut HashMap<u32, Bare>,
    fighters: &mut HashMap<u32, Recorded>,
    id: u32,
    now: f32,
    ms: f32,
) {
    let Some(body) = bodies.get_mut(&id) else { return };
    // The body is drawn where the world has its creature, as the app's drawing follows the world's place.
    if let Some(o) = f.world.place(id) {
        body.here = o.position;
    }
    let update_ms = f.world.update_ms(id, ms);
    body.carrier = fighters.remove(&id).unwrap_or_default();
    {
        let mut cx = StepCx {
            game: f,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: id,
            now,
            frame_ms: ms,
            update_ms,
        };
        step_commands(&mut cx, body);
    }
    body.carrier.now = now;
    body.carrier.hear_plays(f.world, id);
    fighters.insert(id, std::mem::take(&mut body.carrier));
}

/// A world with its area, the bodies of its creatures, the game's data and scripts as a test gives them, and the
/// creatures' clock: what the world's update of an object and the app's two calls into core need.
pub(crate) struct Stage {
    pub(crate) w: World,
    pub(crate) area: u32,
    /// The seconds the frames so far sum to.
    pub(crate) now: f32,
    /// Each creature's body for its command step.
    pub(crate) bodies: HashMap<u32, Bare>,
    /// The movement clips of each creature the client pass moves ([`move_drawn`]); a creature with none stands where
    /// its command steps leave it.
    pub(crate) clips: HashMap<u32, StageClips>,
    /// Each attacker's body for its attack's carrier.
    pub(crate) fighters: HashMap<u32, Recorded>,
    /// What the clip events' hand-out asked of the bodies.
    pub(crate) heard: Heard,
    /// None: no object has a script, and an event the engine delivers now runs none; a test reads it from the
    /// deliveries made ([`Stage::queued`]).
    pub(crate) scripts: Option<Book>,
    pub(crate) data: Option<&'static (dyn Data + Sync)>,
    /// How many of core's plays ([`crate::animation::play::Played`]) the bodies were given.
    played: usize,
}

impl Stage {
    pub(crate) fn new() -> Self {
        let (mut w, area) = world();
        w.slice_mut().set_clock(|| 0);
        Self {
            w,
            area,
            now: 0.0,
            bodies: HashMap::new(),
            fighters: HashMap::new(),
            clips: HashMap::new(),
            heard: Heard::default(),
            scripts: None,
            data: None,
            played: 0,
        }
    }

    /// A living creature at `at` with a body, its timer set as by an update behind it (`ObjectTimer::Update`
    /// 0x006FA1D0's first branch), as every creature of a loaded area has: its first step here is told the frame's
    /// time, not the 0 ms of a creature's very first update.
    pub(crate) fn creature(&mut self, at: Vec3) -> u32 {
        let c = creature(&mut self.w, self.area, 0, at);
        self.w.slice_mut().object_timer_update(c);
        set_health(&mut self.w, c, 10.0);
        self.bodies.insert(c, Bare::default());
        c
    }

    /// The area's walk grid made `grid`, for the command steps' path searches and the melee rings' places; a stage
    /// given none is an area with no grid, where no path is found and no ring place fits.
    pub(crate) fn give_ground(&mut self, grid: crate::ai::pathfinding::grid::WalkGrid) {
        self.w.set_walk_grid(
            self.area,
            grid,
            Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
        );
    }

    /// Open ground 20 m a side about (10, 10), half-metre cells.
    pub(crate) fn give_open_ground(&mut self) {
        /// The cells on a side.
        const SIDE: i32 = 40;
        self.give_ground(crate::ai::pathfinding::grid::WalkGrid::test_grid(
            vec![0u8; (SIDE * SIDE) as usize],
            SIDE,
        ));
    }

    /// `o` is shown: on the client pass's list, so it hears its clips' events, and its controller drawn.
    pub(crate) fn show(&mut self, o: u32) {
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut self.w).game,
            o,
            true,
            0.0,
            0.0,
        );
        crate::world::objects::scene::set_visibility_immediate(&mut self.w, o, true);
        assert!(self.w.visible_order().contains(&o), "fixture: listed");
    }

    /// `o`, shown, walks as a drawn creature: the client pass updates its movement controller with the stage's clips
    /// ([`StageClips`]) and places it by the answer.
    pub(crate) fn animate(&mut self, o: u32) {
        self.show(o);
        self.clips.insert(o, StageClips::default());
    }

    /// `o` is taken out of the scene: hidden, its fade run out at once (a half-second step, then the end branch of the
    /// next update, `UpdateFade` 0x00695A90), off the client pass's list, a creature's controller not drawn.
    pub(crate) fn hide(&mut self, o: u32) {
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut self.w).game,
            o,
            false,
            0.0,
            0.0,
        );
        for dt in [0.5, 0.0] {
            crate::world::objects::scene::tick_scene(&mut self.w, dt, 0.0);
        }
        assert!(!self.w.visible_order().contains(&o), "fixture: off the list");
    }

    /// A playhead of `o` crossed a mark of kind `id` (the number in a clip's file) with `text`.
    pub(crate) fn raise(&mut self, o: u32, id: u32, text: &str) {
        self.w.ecs_mut().resource_mut::<ClipEvents>().raise(ClipEvent {
            owner: o,
            kind: ClipEventKind::of(id),
            clip: Arc::from(""),
            text: Arc::from(text),
        });
    }

    /// `o`'s events go to a [`recorder`] with `tail`, the names it keeps declared on `o`.
    pub(crate) fn listen(&mut self, o: u32, tail: Vec<Op>) {
        let name = format!("{RECORDER}{o}");
        self.w.script_state_mut(o).unwrap().script = name.clone();
        crate::test_support::declare_recorded(&mut self.w, o);
        self.scripts.get_or_insert_with(Book::default).put(name, recorder(tail));
    }

    /// Installs the stage's scripts and tables, as they stand, as its world's script machine: before every call
    /// into the world, since a test gives them after the stage is made.
    fn install_machine(&mut self) {
        if self.scripts.is_some() || self.data.is_some() {
            let machine = StageMachine {
                book: self.scripts.clone().unwrap_or_default(),
                data: self.data,
            };
            self.w.set_script_host(Arc::new(machine));
        }
    }

    /// The script functions over the world with the test's scripts and data.
    pub(crate) fn functions(&mut self) -> Functions<'_> {
        self.install_machine();
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.scripts = self.scripts.as_mut().map(|s| s as &mut dyn Scripts);
        f.game.tables = self.data.map_or(&crate::game::NO_TABLES as &dyn Data, |d| d);
        f
    }

    /// One script command run by `caller`: what it left on the stack.
    pub(crate) fn cmd(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        self.cmd_over(caller, &[], command, args)
    }

    /// [`Stage::cmd`] on a stack that already holds `below`: the whole stack after.
    pub(crate) fn cmd_over(&mut self, caller: u32, below: &[Value], command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = below.iter().chain(args.iter().rev()).cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("contract", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut self.functions()).unwrap();
        machine.stack().to_vec()
    }

    /// One frame of the world's update, `ms` long. First the client pass's hand-out of the clip events raised in the
    /// frame before (`ClientAIMaster::Update` 0x0064A2D0), and that pass's movement of the creatures with movement
    /// clips ([`move_drawn`]). Then each object's update in the pass's order, a creature's ending with its command step
    /// (`CCObject::StepCommands` 0x0073D320) on its body, the creature's fighter the body an attack's and a use's steps
    /// ask. Last the fighters' playheads move by the frame, as the animation task's do after the game's update, and
    /// raise the marks they cross.
    pub(crate) fn frame(&mut self, ms: f32) {
        self.now += ms / 1000.0;
        let now = self.now;
        self.install_machine();
        let (bodies, fighters) = (&mut self.bodies, &mut self.fighters);
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.scripts = self.scripts.as_mut().map(|s| s as &mut dyn Scripts);
        f.game.tables = self.data.map_or(&crate::game::NO_TABLES as &dyn Data, |d| d);
        hand_out_clip_events(&mut f.game, &mut self.heard);
        move_drawn(&mut f.game, bodies, &mut self.clips, ms);
        crate::frame::update_creatures(&mut f.game, ms, false, &crate::frame::OpenHost, &mut |f, id| {
            step_body(f, bodies, fighters, id, now, ms);
        });
        self.take_played();
        self.move_playheads(ms / 1000.0);
    }

    /// The rows core's plays handed the bodies ([`crate::animation::play::Played`]), as each body was asked: its blend
    /// the call's (-1.0 at once; the code -2.0 a fifth of the step, which the stage's tables give as 0 ms, a rate
    /// without end), whether it loops.
    fn take_played(&mut self) {
        use crate::game::commands::animation::Blend;
        let data = self.data.map_or(&crate::game::NO_TABLES as &dyn Data, |d| d);
        let told: Vec<_> = self.w.told_iter::<crate::animation::play::Played>().copied().collect();
        for p in told.iter().skip(self.played) {
            let looping = crate::game::effects::animation::object_animation_loops(&self.w, data, p.object, p.row);
            let blend = match p.blend {
                b if b == crate::animation::play::BLEND_AT_ONCE => Blend::Instant,
                b if !b.is_finite() => Blend::ExitClip,
                b => Blend::Rate(b),
            };
            if let Some(body) = self.bodies.get_mut(&p.object) {
                body.played.push((p.row, blend, looping));
            }
        }
        self.played = told.len();
    }

    /// One frame of the game, `ms` long, walked through core's frame ([`crate::frame::walk_frame`]: the clock advanced
    /// to the stage's seconds, the switch, the client pass, the drain, each object's update, the mode's update), the
    /// stage's bodies its host: the client pass's host part the hand-out of the clip events raised in the frame before
    /// and the movement of the creatures with movement clips ([`move_drawn`]), a creature's step its command step on
    /// its body, as [`Stage::frame`]'s; no switch's host part, no projectiles, no twitch. Last the fighters' playheads
    /// move by the frame, as the animation task's do after the game's update. `at` is told the game at each host part,
    /// before it runs (false) and after (true).
    pub(crate) fn walk(&mut self, ms: f32, at: &mut dyn FnMut(&World, crate::frame::HostPart, bool)) {
        self.now += ms / 1000.0;
        let now = self.now;
        self.install_machine();
        let Self {
            w,
            bodies,
            fighters,
            clips,
            heard,
            scripts,
            data,
            ..
        } = self;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.scripts = scripts.as_mut().map(|s| s as &mut dyn Scripts);
        f.game.tables = data.map_or(&crate::game::NO_TABLES as &dyn Data, |d| d);
        crate::frame::walk_frame(
            &mut f.game,
            &mut crate::game_modes::game_mode_controller::NoHost,
            f64::from(now),
            ms / 1000.0,
            &crate::frame::OpenHost,
            &mut |f, part| {
                at(f.world, part, false);
                match part {
                    crate::frame::HostPart::Client => {
                        hand_out_clip_events(f, heard);
                        move_drawn(f, bodies, clips, ms);
                    }
                    crate::frame::HostPart::Step(turn) => step_body(f, bodies, fighters, turn.id, now, ms),
                    _ => {}
                }
                at(f.world, part, true);
            },
        );
        self.take_played();
        self.move_playheads(ms / 1000.0);
    }

    /// Each fighter's playhead moved on to the frame's end: every mark of the clip it plays that lies after where the
    /// playhead was and not after where it is now is raised, in the clip's order.
    fn move_playheads(&mut self, frame_secs: f32) {
        let now = self.now;
        for (&id, fighter) in &self.fighters {
            let Some((row, began, speed)) = fighter.playing else {
                continue;
            };
            let (from, to) = ((now - frame_secs - began) * speed, (now - began) * speed);
            let mut crossed: Vec<_> = fighter
                .marks
                .get(&row)
                .into_iter()
                .flatten()
                .filter(|(at, ..)| from < *at && *at <= to)
                .collect();
            crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
            for &(_, kind, text) in crossed {
                self.w.ecs_mut().resource_mut::<ClipEvents>().raise(ClipEvent {
                    owner: id,
                    kind: ClipEventKind::of(kind),
                    clip: Arc::from(""),
                    text: Arc::from(text),
                });
            }
        }
    }

    /// `n` frames of [`FRAME_MS`].
    pub(crate) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(FRAME_MS);
        }
    }

    /// The frame's drain of the queued events (`AIMaster::Update` 0x0064AF00) over the test's scripts.
    pub(crate) fn drain(&mut self) {
        self.install_machine();
        let data = self.data.map(|d| d as &dyn Data);
        let scripts = self.scripts.get_or_insert_with(Book::default);
        crate::scripting::events::dispatch(&mut self.w, scripts, data.unwrap_or(&crate::game::NO_TABLES));
    }

    /// The events given since the last call: those the engine delivered now, in the order raised, then those due,
    /// taken off the queue in the order queued: to whom, and the event.
    pub(crate) fn queued(&mut self) -> Vec<(u32, EventData)> {
        std::iter::from_fn(|| self.w.next_given_to())
            .map(|(to, q)| (to, q.event))
            .collect()
    }

    /// The COMMAND_COMPLETE events queued to `o`, taken off the queue: (type, result).
    pub(crate) fn completes(&mut self, o: u32) -> Vec<(i32, i32)> {
        self.queued()
            .into_iter()
            .filter(|(to, e)| *to == o && e.kind == COMMAND_COMPLETE)
            .map(|(_, e)| (e.data.ints()[0], e.data.ints()[1]))
            .collect()
    }

    /// A local int of `o` as its recorder left it; 0 where it never set it.
    pub(crate) fn seen(&mut self, o: u32, name: &str) -> i32 {
        match self.cmd(o, GET_LOCAL_INT, &[O(o), Value::String(name.into())])[..] {
            [I(v)] => v,
            ref other => panic!("{other:?}"),
        }
    }

    /// How many events of `kind` `o`'s recorder has run for.
    pub(crate) fn ran(&mut self, o: u32, kind: i32) -> i32 {
        self.seen(o, &(kind + COUNT_BASE).to_string())
    }

    /// `AddCommand(o, command, front, static, behaviour)`.
    pub(crate) fn add(&mut self, o: u32, command: &Value, front: i32, is_static: i32, behaviour: i32) {
        let added = self.cmd(
            o,
            ADD_COMMAND,
            &[O(o), command.clone(), I(front), I(is_static), I(behaviour)],
        );
        assert_eq!(added, [I(1)]);
    }

    /// `AddCommand(o, command)` at the back, not static, clearing nothing.
    pub(crate) fn give(&mut self, o: u32, command: &Value) {
        self.add(o, command, 0, 0, 0);
    }

    /// `CommandWait(seconds)`.
    pub(crate) fn wait(&mut self, o: u32, seconds: f32) -> Value {
        self.cmd(o, COMMAND_WAIT, &[F(seconds)]).remove(0)
    }

    /// `ClearAllCommands(o, hard)`.
    pub(crate) fn clear(&mut self, o: u32, hard: bool) {
        self.cmd(o, CLEAR_ALL_COMMANDS, &[O(o), I(hard.into())]);
    }

    /// `GetCommandType(GetCurrentCommand(o))`: 0 with none.
    pub(crate) fn current(&mut self, o: u32) -> i32 {
        let c = self.cmd(o, GET_CURRENT_COMMAND, &[O(o)]).remove(0);
        self.type_of(o, c)
    }

    /// `GetCommandType(GetPreviousCommand(o))`: 0 with none.
    pub(crate) fn previous(&mut self, o: u32) -> i32 {
        let c = self.cmd(o, GET_PREVIOUS_COMMAND, &[O(o)]).remove(0);
        self.type_of(o, c)
    }

    fn type_of(&mut self, o: u32, command: Value) -> i32 {
        match self.cmd(o, GET_COMMAND_TYPE, &[command])[..] {
            [I(kind)] => kind,
            ref other => panic!("{other:?}"),
        }
    }

    /// The commands waiting in `o`'s queue, the next first, as a script holds them (`GetCommandQueueSize`,
    /// `GetCommandByIndex`).
    pub(crate) fn queue(&mut self, o: u32) -> Vec<Value> {
        let [I(size)] = self.cmd(o, GET_COMMAND_QUEUE_SIZE, &[O(o)])[..] else {
            panic!("no size")
        };
        (0..size)
            .map(|i| self.cmd(o, GET_COMMAND_BY_INDEX, &[O(o), I(i)]).remove(0))
            .collect()
    }

    /// The types of the commands waiting in `o`'s queue, the next first.
    pub(crate) fn waiting(&mut self, o: u32) -> Vec<i32> {
        self.queue(o).into_iter().map(|c| self.type_of(o, c)).collect()
    }

    /// A draw of weapons under way on `o`: a Sheathing command whose wait of 0 ms is done and whose draw (sub-action
    /// 48, added uninterruptible, `PUSH 0x1` at 0x00742A99) is the front sub-action.
    fn drawing(&mut self, o: u32) {
        let draw = self.cmd(o, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
        self.give(o, &draw);
        self.frame(FRAME_MS);
        assert_eq!(self.current(o), SHEATHING);
        assert_eq!(self.bodies[&o].sheathed.len(), 1, "the draw has begun");
    }
}

/// An attacker's body at `here`, facing +x.
pub(crate) fn open_body(here: Vec3) -> Recorded {
    Recorded {
        here,
        orientation: Some(Vec3::X),
        ..Recorded::default()
    }
}

/// A stage with a creature on open ground and another 6 m along +x from it, out of its reach.
fn duel() -> (Stage, u32, u32) {
    const HERE: Vec3 = Vec3::new(5.0, 10.0, 0.0);
    let mut s = Stage::new();
    s.give_open_ground();
    let c = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X * 6.0);
    s.fighters.insert(c, open_body(HERE));
    (s, c, target)
}

/// A stage and one living creature at the origin.
fn alone() -> (Stage, u32) {
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    (s, c)
}

/// commands.gda (94) as these tests give it: a Wait appends, and hard-clears over a Wait under way; an Attack
/// hard-clears.
const BEHAVIOURS: Tables = Tables {
    ints: &[
        (crate::tables::commands::ID, "AddBehavior", WAIT, 0),
        (crate::tables::commands::ID, "AddBehaviorSelf", WAIT, 2),
        (crate::tables::commands::ID, "AddBehavior", ATTACK, 2),
        (crate::tables::commands::ID, "AddBehaviorSelf", ATTACK, 2),
    ],
    ..Tables::NONE
};

/// The add behaviour a script passes to take the table's (`CMP [ESP+0x30], -1` in `CCObject::QueueCommand` 0x0073CD10).
const FROM_TABLE: i32 = -1;

mod animations;
mod command_data;
mod queueing;
mod saves;
mod starts;
mod step;
mod walks;
