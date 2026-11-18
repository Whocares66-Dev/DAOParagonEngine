//! The commands' contract (the commands page's part 5), a property a test, at the boundary a script, a player or a save
//! observes: a command made and queued by the script commands, the world's update of the owner (`AIMaster::UpdateObjects`
//! 0x0064B010, whose last call for each object is `CCObject::StepCommands` 0x0073D320), and the events the owner's script
//! is given. Each property is exact (an order, a result number, a whole step) unless its test says otherwise.
//!
//! The owner's body is the bare one of the command step's own tests ([`Bare`]: no level), and an attack's carrier is run
//! as the app's performer runs it ([`Stage::frame`]): those two calls are the steps the app holds. A creature the test
//! animates ([`Stage::animate`]) walks as a drawn one: the client pass updates its movement controller with the stage's
//! movement clips ([`StageClips`]: a stop clip whose root motion carries it) and places it, as the app's walk does.

use crate::ai::movement::frame_step::{Frame, StopClip};
use crate::ai::movement::frame_update::MovementAnimation;
use crate::ai::movement::movement_controller::{MovementController, StandingTurn};
use crate::ai::movement::transition::{Held, Kind};
use crate::ai::movement::{MoveFlags, MoveInput};
use crate::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, hand_out_clip_events};
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::CommandHost;
use crate::game::carry_out::tests::{Bare, nowhere};
use crate::game::carry_out::{StepCx, step_commands};
use crate::game::combat::attack::tests_support::pending_turn_recorder;
use crate::game::commands::queue::{TABLE_COMMANDS, queue_player_command};
use crate::game::commands::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, EQUIP_ITEM, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION,
    MOVE_TO_OBJECT, PLAY_ANIMATION, PLAYER_COMMAND_ADDED, SHEATHING, START_CONVERSATION, SUBACTION_WAIT, SUCCESSFUL,
    SWITCH_WEAPON_SETS, TURN, USE_ABILITY, WAIT,
};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_ATTACK, COMMAND_EQUIP_ITEM,
    COMMAND_JUMP_TO_LOCATION, COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION,
    COMMAND_START_CONVERSATION, COMMAND_SWITCH_WEAPON_SET, COMMAND_TURN, COMMAND_UNSHEATHE_WEAPONS, COMMAND_WAIT,
    GET_COMMAND_BY_INDEX, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE, GET_CURRENT_COMMAND, GET_CURRENT_EVENT,
    GET_EVENT_INTEGER, GET_EVENT_TYPE, GET_LOCAL_INT, GET_PREVIOUS_COMMAND, INT_TO_STRING, REMOVE_COMMAND,
    SET_LOCAL_INT,
};
use crate::scripting::events::{EventData, Scripts};
use crate::scripting::machine::{Machine, Op, Pair, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{Tables, creature, set_health, world};
use crate::world::World;
use crate::world::game::Data;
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
    fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, Option<&dyn Data>)) {
        run(&mut self.book.clone(), self.data.map(|d| d as &dyn Data));
    }
}

/// The name of the script [`Stage::listen`] gives an object.
const RECORDER: &str = "recorder";
/// What the recorder adds to an event's type to name the local that counts the events of that type.
const COUNT_BASE: i32 = 1000;
/// The milliseconds of a frame where a test does not care.
pub(crate) const FRAME_MS: f32 = 50.0;

/// `GetCurrentEvent()`.
fn event() -> Op {
    Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    }
}

/// `SetLocalInt(OBJECT_SELF, name, value)`, the value and the name each left on the stack by their ops.
fn set_local(value: Vec<Op>, name: Vec<Op>) -> Vec<Op> {
    let mut ops = value;
    ops.extend(name);
    ops.push(Op::SelfObject);
    ops.push(Op::Action {
        command: SET_LOCAL_INT,
        args: 3,
    });
    ops
}

/// The name of a constant local.
fn named(name: &str) -> Vec<Op> {
    vec![Op::Const(Value::String(name.into()))]
}

/// `GetCommandType(getter(OBJECT_SELF))`.
fn command_type_of(getter: u16) -> Vec<Op> {
    vec![
        Op::SelfObject,
        Op::Action {
            command: getter,
            args: 1,
        },
        Op::Action {
            command: GET_COMMAND_TYPE,
            args: 1,
        },
    ]
}

/// `ops` run only for an event of `kind`.
pub(crate) fn on(kind: i32, ops: Vec<Op>) -> Vec<Op> {
    let skipped: u32 = ops.iter().map(Op::encoded_size).sum();
    let mut out = vec![
        event(),
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(I(kind)),
        Op::Equal(Pair::IntInt),
        Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
    ];
    out.extend(ops);
    out
}

/// A script that records each event it is run for as locals of its object and then runs `tail`: the event's type as
/// "kind", its ints 0 and 1 as "i0" and "i1", its objects 0 and 1 as "o0" and "o1", its creator as "creator"
/// ([`pending_turn_recorder`]); how many events of type t it has had as the local named t + 1000; an event's int 1 as the
/// local named by its type; and, as the event runs, the type of the object's current command as "cur", of its previous
/// command as "prev" and its queue's size as "queued".
pub(crate) fn recorder(tail: Vec<Op>) -> Arc<Script> {
    let count_name = || {
        vec![
            event(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(I(COUNT_BASE)),
            Op::Add(Pair::IntInt),
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
        ]
    };
    let mut counted = count_name();
    counted.extend([
        Op::SelfObject,
        Op::Action {
            command: GET_LOCAL_INT,
            args: 2,
        },
        Op::Const(I(1)),
        Op::Add(Pair::IntInt),
    ]);
    let mut ops = set_local(counted, count_name());
    ops.extend(set_local(
        vec![
            Op::Const(I(1)),
            event(),
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ],
        vec![
            event(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
        ],
    ));
    ops.extend(set_local(command_type_of(GET_CURRENT_COMMAND), named("cur")));
    ops.extend(set_local(command_type_of(GET_PREVIOUS_COMMAND), named("prev")));
    ops.extend(set_local(
        vec![
            Op::SelfObject,
            Op::Action {
                command: GET_COMMAND_QUEUE_SIZE,
                args: 1,
            },
        ],
        named("queued"),
    ));
    ops.extend(tail);
    pending_turn_recorder(ops)
}

/// A world with its area, the bodies of its creatures, the game's data and scripts as a test gives them, and the
/// creatures' clock: what the world's update of an object and the app's two calls into core need.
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
/// How long the stage's stop clip plays, milliseconds, and how much of that its root motion carries the creature: a stop
/// clip's travel is done before its settle, which plays on with the creature standing.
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

/// A drawn creature's movement animation as the stage plays it ([`MovementAnimation`]): no start or turn clips (its walk
/// and run cycles at once, a standing turn by the controller alone), and one stop clip, which its cycles name while they
/// play and whose root motion carries the creature [`STOP_TRAVEL`] at its whole, scaled to the distance the stop begins
/// with (`EnterStop` 0x00A6AD50: a quarter of it at least, the whole for no distance), over its first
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
}

impl StopClip<()> for StageClips {
    fn stop_trigger_guard(&self, controller: &MovementController<()>) -> f32 {
        if controller.anim.stop_row() == STOP_ROW {
            STOP_TRAVEL / 4.0
        } else {
            0.0
        }
    }
    fn stop_clip_travel_left(&self, controller: &MovementController<()>) -> f32 {
        if controller.anim.stop_row() == STOP_ROW {
            STOP_TRAVEL
        } else {
            0.0
        }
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
    fn transition_carried(&self) -> bool {
        self.stop.is_some_and(|s| s.played_ms < STOP_LENGTH_MS)
    }
    fn root_motion_clip_held(&self) -> bool {
        self.transition_carried()
    }
    fn played_ms(&self, _: &()) -> i32 {
        self.stop.map_or(0, |s| s.played_ms)
    }
    fn enter_start(&mut self, _: &mut MovementController<()>, _: f32, _: f32) -> Option<Held<()>> {
        None
    }
    fn enter_stop(&mut self, controller: &MovementController<()>, remaining: f32) -> Option<Held<()>> {
        self.stops.push(remaining);
        if controller.anim.stop_row() != STOP_ROW {
            return None;
        }
        /// The least share of its travel a stop clip is scaled to (`EnterStop` 0x00A6AD50).
        const LEAST_SCALE: f32 = 0.25;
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
        if self.transition_carried() {
            self.cleared += 1;
        }
        self.stop = None;
    }
    fn resume_loops(&mut self, _: &mut crate::ai::movement::anim_controller::MovementAnimController<()>, _: bool) {}
    fn enter_idle(&mut self, _: &()) {
        self.stop = None;
    }
    fn idle_after_stop(&mut self, _: &MovementController<()>, _: Option<&()>) {
        self.stop = None;
    }
    /// The cycles name the stop clip while the controller moves on them.
    fn play_loops(&mut self, controller: &mut MovementController<()>, _: MoveInput, flags: MoveFlags, _: i32) {
        // The stage's loops are no rows of the loop lists: their event 25 names the stop in any mode (0x00A6C1CB).
        const STAGE_LOOP_ROW: i32 = 0;
        if flags.moves() {
            controller.anim.on_set_transition(STAGE_LOOP_ROW, STOP_ROW);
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
fn move_drawn(f: &mut Functions<'_>, bodies: &mut HashMap<u32, Bare>, clips: &mut HashMap<u32, StageClips>, ms: f32) {
    let ends = std::mem::take(&mut f.world.command_ends);
    for o in f.world.visible_order().to_vec() {
        let (Some(body), Some(anim)) = (bodies.get_mut(&o), clips.get_mut(&o)) else {
            continue;
        };
        if f.world.creature_dead(o) {
            continue;
        }
        let ended: Vec<_> = ends.iter().filter(|e| e.object == o).collect();
        if !ended.is_empty() {
            let (drop_walk, turn_end) = (ended.iter().any(|e| e.drop_walk), ended.iter().any(|e| e.turn_end));
            crate::game::end_shared::end_controller(&mut body.controller, drop_walk, turn_end);
        }
        let whole_ms = crate::ai::movement::controller_ms(ms / 1000.0);
        body.carrying.movement_tick(&mut body.controller, whole_ms);
        let Some(at) = f.world.get(o).map(|c| c.position) else {
            continue;
        };
        let drawn = crate::world::objects::scene::controller_drawn(f.world, o);
        let in_combat = crate::game::approach::is_in_combat(f.world, o);
        let pace = crate::ai::movement::get_speed(f.world, o, body.table_speed(in_combat));
        let (updated, to) = {
            let functions = &*f;
            let target = body.controller.move_target;
            let aim = |from: Vec3| {
                target.map(|t| {
                    crate::ai::strafe::direction_to_target(from, crate::ai::strafe::aim_point(functions, t, from))
                })
            };
            let mut frame = Frame {
                ms: whole_ms,
                position: at,
                orientation: body.controller.orientation,
                ground_normal: Vec3::Z,
                pace,
                in_combat,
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
            f.world.moving.insert(o);
        } else {
            f.world.moving.remove(&o);
            f.world.move_direction.remove(&o);
        }
        let held = updated.clip_began || anim.root_motion_clip_held();
        if let Some(turned) = updated.turned.filter(|_| !held) {
            body.controller.orientation = turned;
            if let Some(c) = f.world.get_mut(o) {
                c.orientation = turned;
            }
        }
        let placed = if body.controller.controlled(updated.moving) && !held {
            Some(to)
        } else {
            anim.carry(at, whole_ms)
        };
        if let Some(to) = placed {
            let stepped = (to - at).xy();
            if stepped.length_squared() > 0.0 {
                f.world.move_direction.insert(o, stepped);
            }
            f.set_position(o, to, false);
        }
    }
}

pub(crate) struct Stage {
    pub(crate) w: World,
    pub(crate) area: u32,
    /// The seconds the frames so far sum to.
    pub(crate) now: f32,
    /// Each creature's body for its command step.
    pub(crate) bodies: HashMap<u32, Bare>,
    /// The movement clips of each creature the client pass moves ([`move_drawn`]); a creature with none stands where its
    /// command steps leave it.
    pub(crate) clips: HashMap<u32, StageClips>,
    /// Each attacker's body for its attack's carrier.
    pub(crate) fighters: HashMap<u32, Recorded>,
    /// What the clip events' hand-out asked of the bodies.
    pub(crate) heard: Heard,
    /// None: no object has a script, and an event the engine delivers now runs none; a test reads it from the
    /// deliveries made ([`Stage::queued`]).
    pub(crate) scripts: Option<Book>,
    pub(crate) data: Option<&'static (dyn Data + Sync)>,
}

impl Stage {
    pub(crate) fn new() -> Self {
        let (mut w, area) = world();
        w.slice.set_clock(|| 0);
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
        }
    }

    /// A living creature at `at` with a body, its timer set as by an update behind it (`ObjectTimer::Update` 0x006FA1D0's
    /// first branch), as every creature of a loaded area has: its first step here is told the frame's time, not the 0 ms
    /// of a creature's very first update.
    pub(crate) fn creature(&mut self, at: Vec3) -> u32 {
        let c = creature(&mut self.w, self.area, 0, at);
        self.w.slice.object_timer_update(c);
        set_health(&mut self.w, c, 10.0);
        self.bodies.insert(c, Bare::default());
        c
    }

    /// The area's walk grid made `grid`, for the command steps' path searches and the melee rings' places; a stage given
    /// none is an area with no grid, where no path is found and no ring place fits.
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
        crate::world::objects::scene::set_visibility_immediate(&mut self.w, o, true);
        crate::world::objects::scene::set_visible(&mut self.w, o, true, 0.0, 0.0);
        assert!(self.w.visible_order().contains(&o), "fixture: listed");
    }

    /// `o`, shown, walks as a drawn creature: the client pass updates its movement controller with the stage's clips
    /// ([`StageClips`]) and places it by the answer.
    pub(crate) fn animate(&mut self, o: u32) {
        self.show(o);
        self.clips.insert(o, StageClips::default());
    }

    /// `o` is taken out of the scene at once: off the client pass's list, a creature's controller not drawn.
    pub(crate) fn hide(&mut self, o: u32) {
        crate::world::objects::scene::set_visible(&mut self.w, o, false, 0.0, 0.0);
        crate::world::objects::scene::set_visibility_immediate(&mut self.w, o, false);
        assert!(!self.w.visible_order().contains(&o), "fixture: off the list");
    }

    /// A playhead of `o` crossed a mark of kind `id` (the number in a clip's file) with `text`.
    pub(crate) fn raise(&mut self, o: u32, id: u32, text: &str) {
        self.w.clip_events.raise(ClipEvent {
            owner: o,
            kind: ClipEventKind::of(id),
            clip: Arc::from(""),
            text: text.to_owned(),
        });
    }

    /// `o`'s events go to a [`recorder`] with `tail`.
    pub(crate) fn listen(&mut self, o: u32, tail: Vec<Op>) {
        let name = format!("{RECORDER}{o}");
        self.w.get_mut(o).unwrap().script = name.clone();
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
        let mut f = Functions::new(&mut self.w);
        f.scripts = self.scripts.as_mut().map(|s| s as &mut dyn Scripts);
        f.data = self.data.map(|d| d as &dyn Data);
        f
    }

    /// One script command run by `caller`: what it left on the stack.
    pub(crate) fn cmd(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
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
    /// frame before (`ClientAIMaster::Update` 0x0064A2D0), and that pass's movement of the creatures with movement clips
    /// ([`move_drawn`]). Then each object's update in the pass's order, a creature's
    /// ending with its command step (`CCObject::StepCommands` 0x0073D320) on its body, the creature's fighter the body an
    /// attack's and a use's steps ask. Last the fighters' playheads move by the frame, as the animation task's do after the
    /// game's update, and raise the marks they cross.
    pub(crate) fn frame(&mut self, ms: f32) {
        self.now += ms / 1000.0;
        let now = self.now;
        // The world's count of steps, which the host's frame moves on (a finished command ends at a later step's head).
        self.w.step += 1;
        self.install_machine();
        let (bodies, fighters) = (&mut self.bodies, &mut self.fighters);
        let mut f = Functions::new(&mut self.w);
        f.scripts = self.scripts.as_mut().map(|s| s as &mut dyn Scripts);
        f.data = self.data.map(|d| d as &dyn Data);
        hand_out_clip_events(&mut f, &mut self.heard);
        if !self.clips.is_empty() {
            move_drawn(&mut f, bodies, &mut self.clips, ms);
        }
        crate::frame::update_creatures(&mut f, ms, false, &crate::frame::OpenHost, &mut |f, id| {
            let Some(body) = bodies.get_mut(&id) else { return };
            // The body is drawn where the world has its creature, as the app's drawing follows the world's place.
            if let Some(o) = f.world.get(id) {
                body.here = o.position;
            }
            let update_ms = f.world.update_ms(id, ms);
            let data = f.data;
            body.carrier = fighters.remove(&id).unwrap_or_default();
            {
                let mut cx = StepCx {
                    f: &mut *f,
                    ctx: crate::ai::move_update::PathContext {
                        data,
                        scene: None,
                        focus: None,
                        safe_spot: &nowhere,
                    },
                    object: id,
                    now,
                    frame_ms: ms,
                    update_ms,
                };
                step_commands(&mut cx, body);
            }
            fighters.insert(id, std::mem::take(&mut body.carrier));
        });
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
                self.w.clip_events.raise(ClipEvent {
                    owner: id,
                    kind: ClipEventKind::of(kind),
                    clip: Arc::from(""),
                    text: text.to_owned(),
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
        crate::scripting::events::dispatch(&mut self.w, scripts, data);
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
            .map(|(_, e)| (e.ints[0], e.ints[1]))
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

    /// The types of the commands waiting in `o`'s queue, the next first (`GetCommandQueueSize`, `GetCommandByIndex`).
    pub(crate) fn waiting(&mut self, o: u32) -> Vec<i32> {
        let [I(size)] = self.cmd(o, GET_COMMAND_QUEUE_SIZE, &[O(o)])[..] else {
            panic!("no size")
        };
        (0..size)
            .map(|i| {
                let c = self.cmd(o, GET_COMMAND_BY_INDEX, &[O(o), I(i)]).remove(0);
                self.type_of(o, c)
            })
            .collect()
    }

    /// A draw of weapons under way on `o`: a Sheathing command whose wait of 0 ms is done and whose draw (sub-action 48,
    /// added uninterruptible, `PUSH 0x1` at 0x00742A99) is the front sub-action.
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

/// commands.gda (94) as these tests give it: a Wait appends, and hard-clears over a Wait under way; an Attack hard-clears.
const BEHAVIOURS: Tables = Tables {
    ints: &[
        (TABLE_COMMANDS, "AddBehavior", WAIT, 0),
        (TABLE_COMMANDS, "AddBehaviorSelf", WAIT, 2),
        (TABLE_COMMANDS, "AddBehavior", ATTACK, 2),
        (TABLE_COMMANDS, "AddBehaviorSelf", ATTACK, 2),
    ],
    ..Tables::NONE
};

/// The add behaviour a script passes to take the table's (`CMP [ESP+0x30], -1` in `CCObject::QueueCommand` 0x0073CD10).
const FROM_TABLE: i32 = -1;

/// Property 1 (`CCObject::QueueCommand` 0x0073CD10: `param_3 == 1` pushes at the front, any other value at the back;
/// `ScriptCommand::ADDCOMMAND` 0x0066E0E0 hands the script's int on raw): a command lands at the front only for a front
/// of exactly 1.
#[test]
fn p1_a_command_lands_at_the_front_only_for_a_front_of_exactly_one() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 1.0);
    let turn = s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0);
    let play = s.cmd(c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    s.add(c, &wait, 0, 0, 0);
    s.add(c, &turn, 1, 0, 0);
    s.add(c, &play, 2, 0, 0);
    assert_eq!(s.waiting(c), [TURN, WAIT, PLAY_ANIMATION]);
}

/// Property 1 (`CCObject::QueueCommand` 0x0073CD10 with `CCObject::GetCurrentCommandType` 0x0073C600): with the add
/// behaviour -1 the type's row of commands.gda decides, its AddBehaviorSelf only when the command under way has the
/// type; a command of the type that only waits in the queue does not count.
#[test]
fn p1_the_tables_self_column_counts_only_for_the_command_under_way() {
    let (mut s, c) = alone();
    s.data = Some(&BEHAVIOURS);
    let first = s.wait(c, 5.0);
    s.add(c, &first, 0, 0, FROM_TABLE);
    // A Wait waits in the queue, none is under way: AddBehavior (0), nothing cleared.
    let second = s.wait(c, 5.0);
    s.add(c, &second, 0, 0, FROM_TABLE);
    assert_eq!(s.waiting(c), [WAIT, WAIT]);
    // The first is under way: AddBehaviorSelf (2), the hard clear.
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![WAIT]));
    let third = s.wait(c, 5.0);
    s.add(c, &third, 0, 0, FROM_TABLE);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![WAIT]));
    assert_eq!(s.completes(c), [(WAIT, CLEARED)]);
}

/// Property 1 (`CCObject::QueueCommand` 0x0073CD10, the event built at 0x0073CD94 and run by `RunEventScript` at
/// 0x0073CDD1; `CCObject::QueuePlayerCommand` 0x0073D060): a player's command runs PLAYER_COMMAND_ADDED (94) on the
/// owner's script, creator and object 0 the owner and int 0 the type, before the add behaviour's clear and before the
/// command is in the queue.
#[test]
fn p1_a_players_command_runs_player_command_added_before_the_clear_and_the_queueing() {
    let (mut s, c) = alone();
    s.data = Some(&BEHAVIOURS);
    s.listen(c, Vec::new());
    let (first, second) = (s.wait(c, 5.0), s.wait(c, 5.0));
    s.give(c, &first);
    s.give(c, &second);
    s.frame(FRAME_MS);
    let target = s.creature(Vec3::new(20.0, 0.0, 0.0));
    let order = CommandData {
        kind: ATTACK,
        ints: vec![0],
        objects: vec![target],
        ..CommandData::default()
    };
    assert!(queue_player_command(&mut s.functions(), c, order, false));
    assert_eq!(s.ran(c, PLAYER_COMMAND_ADDED), 1, "run before the call returned");
    assert_eq!(s.seen(c, "kind"), PLAYER_COMMAND_ADDED);
    assert_eq!(s.seen(c, "i0"), ATTACK);
    let o = s.w.get(c).unwrap();
    assert_eq!(o.locals.objects.get("o0").copied(), Some(c));
    assert_eq!(o.locals.objects.get("creator").copied(), Some(c));
    // As the event ran: the Wait still under way, the other Wait alone in the queue.
    assert_eq!((s.seen(c, "cur"), s.seen(c, "queued")), (WAIT, 1));
    // After: the table's hard clear done, the order alone in the queue.
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![ATTACK]));
}

/// Property 1 (`CCObject::QueueCommand` 0x0073CD10, 0x0073CE39..0x0073CE56): the add behaviour 3 clears hard when the
/// new command's object 0 is not the creature's attack target, and softly when it is.
#[test]
fn p1_add_behaviour_three_is_hard_only_for_another_target_than_the_attack_target() {
    for (same, ends) in [(true, false), (false, true)] {
        let (mut s, c) = alone();
        let target = s.creature(Vec3::new(20.0, 0.0, 0.0));
        let other = s.creature(Vec3::new(0.0, 20.0, 0.0));
        // The creature's attack target (its combat record's +4), as an attack's start leaves it (0x00742FD0).
        s.w.get_mut(c).unwrap().creature.combat.set_attack_target(Some(target));
        s.drawing(c);
        let at = if same { target } else { other };
        let attack = s.cmd(c, COMMAND_ATTACK, &[O(at), I(0)]).remove(0);
        s.add(c, &attack, 0, 0, 3);
        assert_eq!(s.current(c) == 0, ends, "same target {same}");
        assert_eq!(s.waiting(c), [ATTACK]);
    }
}

/// Property 1 (`CCObject::QueueCommand` 0x0073CD10: the chain of tests on the behaviour ends at `JNZ 0x0073ce90` for any
/// value but 1, 2 and 3): any other add behaviour clears nothing.
#[test]
fn p1_an_add_behaviour_other_than_one_two_or_three_clears_nothing() {
    for behaviour in [0, 4, 7, -5] {
        let (mut s, c) = alone();
        let (first, second, third) = (s.wait(c, 5.0), s.wait(c, 5.0), s.wait(c, 5.0));
        s.give(c, &first);
        s.give(c, &second);
        s.frame(FRAME_MS);
        s.add(c, &third, 0, 0, behaviour);
        assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![WAIT, WAIT]), "{behaviour}");
        assert!(s.queued().is_empty(), "{behaviour}");
    }
}

/// Property 2 (`CCObject::ForScript_ClearAllCommands` 0x0073C930: each queued command whose static word is 0 is taken
/// out and released, with no call of the end): a soft clear keeps the queued static commands and drops the others
/// with no event, and a dropped one never becomes the previous command.
#[test]
fn p2_a_clear_drops_the_queued_commands_not_static_with_no_event() {
    for hard in [false, true] {
        let (mut s, c) = alone();
        let wait = s.wait(c, 5.0);
        let turn = s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0);
        s.add(c, &wait, 0, 0, 0);
        s.add(c, &turn, 0, 1, 0);
        s.add(c, &wait, 0, 0, 0);
        s.clear(c, hard);
        assert_eq!(s.waiting(c), [TURN], "hard {hard}");
        assert!(s.queued().is_empty(), "hard {hard}");
        assert_eq!(s.previous(c), 0, "hard {hard}");
    }
}

/// Property 2 with property 6's second half (`CCObject::ClearCurrentCommand` 0x0073C730 called with (-2, 0, hard,
/// andStatic); `Commands::SendCommandComplete` 0x00743DD0 queues the event when the end is not immediate, 0x00743F2C):
/// a soft clear ends a command whose first sub-action is interruptible (a wait's, added with byte 0 at 0x00742950) with
/// -2; the command is the previous command when the clear returns, and its COMMAND_COMPLETE is queued, not run.
#[test]
fn p2_a_soft_clear_ends_a_wait_with_minus_two_and_queues_its_event() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    s.clear(c, false);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "queued, not run inside the clear");
    s.drain();
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1);
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (WAIT, CLEARED));
}

/// Property 2 (`CCObject::ClearCurrentCommand` 0x0073C730: the front sub-action's byte +4, or `hard == 1`;
/// `Commands::SheathingStart` 0x007429F0 adds the draw with the byte 1): a soft clear leaves a command whose front
/// sub-action is uninterruptible under way, and a hard clear ends it with -2.
#[test]
fn p2_a_soft_clear_leaves_an_uninterruptible_sub_action_and_a_hard_clear_ends_it() {
    let (mut s, c) = alone();
    s.drawing(c);
    s.clear(c, false);
    assert_eq!(s.current(c), SHEATHING, "the soft clear leaves the draw");
    assert!(s.queued().is_empty());
    s.clear(c, true);
    assert_eq!((s.current(c), s.previous(c)), (0, SHEATHING));
    assert_eq!(s.completes(c), [(SHEATHING, CLEARED)]);
}

/// Property 2 (`CCObject::ClearCurrentCommand` 0x0073C730: a command whose static word is 1 is ended only when the end is
/// immediate, the step's own, or the clear asks for static ones; `ForScript_ClearAllCommands` 0x0073C930 passes its
/// second argument on, which the script command gives as 0; `ForScript_RemoveCommand` 0x0073C9E0 calls (-2, 0, 1, 0)):
/// a static command under way survives a hard ClearAllCommands, ClearCurrentCommand and RemoveCommand, and ends by its
/// own finish with success.
#[test]
fn p2_a_static_command_under_way_survives_every_script_clear_and_ends_by_its_own_finish() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.add(c, &wait, 0, 1, 0);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), WAIT);
    s.clear(c, true);
    assert_eq!(s.current(c), WAIT, "ClearAllCommands, hard");
    s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(c)]);
    assert_eq!(s.current(c), WAIT, "ClearCurrentCommand");
    let under_way = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    s.cmd(c, REMOVE_COMMAND, &[O(c), under_way]);
    assert_eq!(s.current(c), WAIT, "RemoveCommand");
    assert!(s.queued().is_empty());
    s.frames(4);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// Property 2 (`CCObject::ClearCurrentCommand` 0x0073C730 reads the byte +4 of the list's first sub-action, whatever
/// the command's type; each start adds its first sub-action with the byte 0: an attack's approach at 0x007431E3, a
/// turn's at 0x00742254): a soft clear ends an attack still approaching and a turn still turning with -2.
#[test]
fn p2_a_soft_clear_ends_any_command_whose_front_sub_action_is_interruptible() {
    // An attack walking to a target out of reach.
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK, "still approaching");
    s.clear(c, false);
    assert_eq!(s.current(c), 0, "the approach gives way");
    assert_eq!(s.completes(c), [(ATTACK, CLEARED)]);
    // A turn under way.
    let (mut s, c) = alone();
    let turn = s.cmd(c, COMMAND_TURN, &[F(135.0)]).remove(0);
    s.give(c, &turn);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN);
    assert!(!s.w.finished(c), "still turning");
    s.clear(c, false);
    assert_eq!(s.current(c), 0, "the turn gives way");
    assert_eq!(s.completes(c), [(TURN, CLEARED)]);
}

/// Property 2 (`CCObject::ForScript_RemoveCommand` 0x0073C9E0): a queued command of the sequence number is taken out
/// with no event, static or not; the one under way is ended as a hard clear ends it, with -2.
#[test]
fn p2_remove_command_takes_a_queued_command_silently_and_ends_the_one_under_way_hard() {
    let (mut s, c) = alone();
    s.drawing(c);
    let wait = s.wait(c, 5.0);
    s.add(c, &wait, 0, 1, 0);
    let queued = s.cmd(c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]).remove(0);
    s.cmd(c, REMOVE_COMMAND, &[O(c), queued]);
    assert!(s.waiting(c).is_empty(), "the queued static command is gone");
    assert!(s.queued().is_empty(), "with no event");
    let under_way = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    s.cmd(c, REMOVE_COMMAND, &[O(c), under_way]);
    assert_eq!((s.current(c), s.previous(c)), (0, SHEATHING));
    assert_eq!(s.completes(c), [(SHEATHING, CLEARED)]);
}

/// Property 3 (`CCObject::QueueCommand` 0x0073CD10 pushes on the queue at +0x2CC; the current slot is written only by
/// `CSCommandHandler::Start` 0x00742DA0, from `CCObject::StartNextCommand` 0x0073C7D0 in the owner's step): a command
/// queued on an idle owner is not the current command until the owner's next step.
#[test]
fn p3_a_queued_command_is_not_current_until_the_owners_next_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![WAIT]));
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), 0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![]));
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), WAIT);
}

/// Property 3 after a clear (`CurrentActionQueue::ReleaseSubActions` 0x00745B10 empties the list in the clear;
/// `CCObject::StepCommands` 0x0073D320 then finds no command under way and starts the queue's head): the command behind
/// a cleared attack is started at the owner's next step.
#[test]
fn p3_the_command_behind_a_cleared_attack_starts_at_the_owners_next_step() {
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(c)]);
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), WAIT);
}

/// Property 3 (`CCObject::StepCommands` 0x0073D320 does nothing for an object whose active byte is 0, 0x0073D34D;
/// `CCCreature::Update` 0x006BE4B0 returns at its head for one, 0x006BE4D9): an inactive owner starts nothing and ends
/// nothing while that lasts.
#[test]
fn p3_an_inactive_owner_starts_and_ends_nothing() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.w.get_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![WAIT]), "nothing starts");
    s.w.get_mut(c).unwrap().active = true;
    s.frames(3);
    // The wait is over and the command only waits for the next step's head.
    assert_eq!(s.current(c), WAIT);
    s.w.get_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!(s.current(c), WAIT, "nothing ends");
    assert!(s.completes(c).is_empty());
    s.w.get_mut(c).unwrap().active = true;
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// Property 3 (`CCCreature::Update` 0x006BE4B0 returns at its head for a creature that takes part in the dialogue under
/// way, 0x006BE515, before its timer is stepped at 0x006BE58D): while it lasts nothing of the creature's starts or
/// ends, and its first step after is told the whole time, so a wait shorter than the dialogue is over at that step.
#[test]
fn p3_a_dialogues_participant_starts_and_ends_nothing_and_is_told_the_whole_time_after() {
    let (mut s, c) = alone();
    let (first, second) = (s.wait(c, 0.3), s.wait(c, 5.0));
    s.give(c, &first);
    s.give(c, &second);
    s.frame(100.0);
    assert_eq!(s.current(c), WAIT);
    s.w.frozen.insert(c);
    for _ in 0..5 {
        s.frame(100.0);
    }
    assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![WAIT]));
    assert!(s.completes(c).is_empty(), "nothing ends while it takes part");
    s.w.frozen.remove(&c);
    // The first step after: its timer's step is the dialogue's whole time, past the wait's 300 ms.
    s.frame(100.0);
    assert!(
        s.completes(c).is_empty(),
        "the wait's last sub-action answers 1 in this step"
    );
    s.frame(100.0);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// Property 3 (`CCObject::StepCommands` 0x0073D320: the head ends a current command whose list is empty with
/// `ClearCurrentCommand(1, 1, 1, 0)`, 0x0073D360; `Commands::MoveToObjectStart` 0x00746F00 adds nothing for a target id
/// that names no object, and the equip's start is the stub answering 1, 0x007421D0): a command whose start adds no
/// sub-action is current for one step and ends with result 1 at the owner's next step.
#[test]
fn p3_a_start_that_adds_no_sub_action_is_current_one_step_and_ends_with_success() {
    let (mut s, c) = alone();
    let gone = s.creature(Vec3::new(5.0, 0.0, 0.0));
    let walk = s
        .cmd(c, COMMAND_MOVE_TO_OBJECT, &[O(gone), I(1), F(1.0), I(0), F(3.0)])
        .remove(0);
    let item = s.w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let equip = s.cmd(c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
    s.w.destroy(gone);
    for (command, kind) in [(walk, MOVE_TO_OBJECT), (equip, EQUIP_ITEM)] {
        s.give(c, &command);
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), kind, "current for one step");
        assert!(s.completes(c).is_empty());
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), 0);
        assert_eq!(s.completes(c), [(kind, SUCCESSFUL)]);
    }
}

/// Property 3 for an object that is no creature (`CCPlaceable::Update` 0x0074DA40 ends with `StepCommands`;
/// `Commands::MoveToLocationStart` 0x00745630 adds its sub-actions only through the owner's creature cast): a
/// placeable's move is started at its step, is current for that step, and ends with result 1 at the next.
#[test]
fn p3_a_move_by_an_object_that_is_no_creature_ends_with_success_at_its_next_step() {
    let mut s = Stage::new();
    let chest = s.w.add(ObjectType::Placeable, "chest", "chest", s.area, Vec3::ZERO);
    s.w.get_mut(chest).unwrap().active = true;
    let here = crate::test_support::location_cell(&mut s.w);
    let walk = s.cmd(chest, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(0)]).remove(0);
    s.give(chest, &walk);
    s.frame(FRAME_MS);
    assert_eq!(s.current(chest), MOVE_TO_LOCATION, "started at its own step");
    assert!(s.completes(chest).is_empty());
    s.frame(FRAME_MS);
    assert_eq!((s.current(chest), s.previous(chest)), (0, MOVE_TO_LOCATION));
    assert_eq!(s.completes(chest), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

/// Property 4 (`CCObject::RunCurrentCommand` 0x0073CB60 never ends the command; `CCObject::StepCommands` 0x0073D320
/// ends one with an empty list at its head): the step in which the last sub-action answers 1 leaves the command current
/// and sends nothing; the next step ends it with result 1.
#[test]
fn p4_a_finished_command_stays_current_until_the_head_of_the_next_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(
        s.current(c),
        WAIT,
        "the wait's time is out and the command still current"
    );
    assert!(s.completes(c).is_empty());
    s.frame(100.0);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// Property 4 (`CCObject::ClearCurrentCommand` 0x0073C730 ends a command whose list is empty, hard or soft): a clear
/// that arrives between the step that finished a command and the next step ends it with -2 instead, once.
#[test]
fn p4_a_clear_before_the_next_step_ends_a_finished_command_as_cleared() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    s.clear(c, false);
    assert_eq!(s.current(c), 0);
    s.frames(2);
    assert_eq!(s.completes(c), [(WAIT, CLEARED)]);
}

/// Property 4 (`CCObject::StepCommands` 0x0073D320: an answer of `RunCurrentCommand` other than 0 and 1 is handed to
/// `ClearCurrentCommand(answer, 1, 1, 0)` in the same call, 0x0073D436): a sub-action's failure ends the command in
/// that step with the answer as its result. The failure here is an attack's approach finding its target gone
/// (`CSSubActionHandler::ApproachMelee` 0x007AA560, -7).
#[test]
fn p4_a_failing_sub_action_ends_the_command_in_that_step_with_its_answer() {
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(
        (s.current(c), s.previous(c)),
        (0, ATTACK),
        "ended in the step that failed"
    );
    assert_eq!(
        s.completes(c),
        [(ATTACK, crate::game::combat::attack::TARGET_DESTROYED)]
    );
}

/// Property 4 with the wait's handler (`CSSubActionHandler::Wait` 0x007A20C0 answers -1 for an owner
/// `ForScript_IsDead` names; `CCObject::StepCommands` 0x0073D320 and `CCCreature::Update` 0x006BE4B0 have no test of the
/// owner's death): a dead creature's wait is started at its step and fails with -1 in that step.
#[test]
fn p4_a_dead_owners_wait_fails_with_minus_one_at_its_first_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    set_health(&mut s.w, c, 0.0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert_eq!(s.completes(c), [(WAIT, crate::game::combat::attack::FAILED)]);
}

/// Property 5 (`Commands::SendCommandComplete` 0x00743DD0): COMMAND_COMPLETE (36) carries the owner as creator and
/// object 0, the command's object 0 as object 1 (-1 for a command with none), the type as int 0 and the result as int 1,
/// and for a UseAbility its int 0, the ability, as int 2.
#[test]
fn p5_command_complete_carries_the_owner_the_commands_object_its_type_and_its_result() {
    const ABILITY: i32 = 10_001;
    /// The one COMMAND_COMPLETE of the command `give` queues, started by a step and then ended by ClearCurrentCommand.
    fn ended(give: impl FnOnce(&mut Stage, u32, u32)) -> (EventData, u32, u32) {
        let (mut s, c, target) = duel();
        give(&mut s, c, target);
        s.frame(FRAME_MS);
        s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        let mut events = s.queued();
        events.retain(|(_, e)| e.kind == COMMAND_COMPLETE);
        assert_eq!(events.len(), 1);
        let (to, e) = events.remove(0);
        assert_eq!((to, e.creator), (c, c));
        (e, c, target)
    }
    let (e, c, _) = ended(|s, c, _| {
        let wait = s.wait(c, 5.0);
        s.give(c, &wait);
    });
    assert_eq!(e.objects[..2], [c, OBJECT_INVALID]);
    assert_eq!(e.ints[..2], [WAIT, CLEARED]);
    let (e, c, target) = ended(|s, c, target| {
        let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
        s.give(c, &attack);
    });
    assert_eq!(e.objects[..2], [c, target]);
    assert_eq!(e.ints[..2], [ATTACK, CLEARED]);
    let (e, ..) = ended(|s, c, target| {
        s.w.add_command(
            c,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![ABILITY],
                objects: vec![target],
                ..CommandData::default()
            },
        );
    });
    assert_eq!(e.ints, [USE_ABILITY, CLEARED, ABILITY]);
}

/// Property 5 (`Commands::EndShared` 0x00746900 empties the current slot and calls `SetPreviousCommand` before
/// `SendCommandComplete` 0x00743DD0): while COMMAND_COMPLETE's script runs, GetPreviousCommand answers the ended command
/// and GetCurrentCommand none.
#[test]
fn p5_during_command_complete_the_ended_command_is_the_previous_one_and_none_is_current() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let (wait, turn) = (s.wait(c, 0.1), s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0));
    s.give(c, &wait);
    s.give(c, &turn);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1);
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (WAIT, SUCCESSFUL));
    assert_eq!((s.seen(c, "cur"), s.seen(c, "prev")), (0, WAIT));
    assert_eq!(s.seen(c, "queued"), 1, "the next command not yet started");
}

/// Property 5 (`Commands::EndShared` 0x00746900 calls `SendCommandComplete` only for a command whose signal word is
/// set, 0x007469EA; `CCObject::QueueNewCommand` 0x0073D000 writes the word from its last argument): a command queued
/// with the signal clear ends with no event, and is the previous command all the same.
#[test]
fn p5_a_command_queued_with_the_signal_clear_sends_no_command_complete() {
    let (mut s, c) = alone();
    s.w.add_command(
        c,
        CommandData {
            kind: WAIT,
            floats: vec![0.1],
            silent: true,
            ..CommandData::default()
        },
    );
    s.frames(6);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert!(s.queued().iter().all(|(_, e)| e.kind != COMMAND_COMPLETE));
}

/// Property 6 (`Commands::SendCommandComplete` 0x00743DD0 runs the event at once for an immediate end, 0x00743EFA;
/// `CCObject::StepCommands` 0x0073D320 calls `StartNextCommand` after the head's end, 0x0073D37C): the success's
/// COMMAND_COMPLETE runs inside the step, and a command its script queues is started in that same step.
#[test]
fn p6_a_command_queued_by_the_successs_command_complete_starts_in_that_step() {
    let (mut s, c) = alone();
    // AddCommand(OBJECT_SELF, CommandTurn(30.0), FALSE, FALSE, 0), once: for the Wait's end.
    let queue_a_turn = vec![
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(F(30.0)),
        Op::Action {
            command: COMMAND_TURN,
            args: 1,
        },
        Op::SelfObject,
        Op::Action {
            command: ADD_COMMAND,
            args: 5,
        },
        // The command's answer.
        Op::MovSp(-4),
    ];
    s.listen(c, on(COMMAND_COMPLETE, queue_a_turn));
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!((s.current(c), s.ran(c, COMMAND_COMPLETE)), (WAIT, 0));
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1);
    assert_eq!(s.previous(c), WAIT);
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (TURN, vec![]),
        "queued by the handler, started in the same step"
    );
}

/// Property 6 (`CCObject::StepCommands` 0x0073D320 ends a failure through `ClearCurrentCommand(answer, 1, 1, 0)`, the
/// immediate word 1, so `Commands::SendCommandComplete` 0x00743DD0 runs the event at once, 0x00743EFA): a failure's
/// COMMAND_COMPLETE runs on the owner's script inside the step that failed.
#[test]
fn p6_a_failures_command_complete_runs_inside_the_step_that_failed() {
    let (mut s, c, target) = duel();
    s.listen(c, Vec::new());
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1, "run before the step returned");
    assert_eq!(
        (s.seen(c, "i0"), s.seen(c, "i1")),
        (ATTACK, crate::game::combat::attack::TARGET_DESTROYED)
    );
}

/// Property 7 (`CCObject::RunCurrentCommand` 0x0073CB60: a sub-action that answers 1 is released and the walk goes on
/// at the list's head in the same call; `CSSubActionHandler::Wait` 0x007A20C0 answers 1 on its first call for a length
/// of 0; `Commands::SheathingStart` 0x007429F0 adds a wait and then the draw): a wait of 0 ms costs no step, the draw
/// behind it beginning in the step that starts the command.
#[test]
fn p7_a_wait_of_zero_costs_no_step_of_what_follows_it() {
    let (mut s, c) = alone();
    let draw = s.cmd(c, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    s.give(c, &draw);
    s.frame(FRAME_MS);
    assert_eq!(s.bodies[&c].sheathed.len(), 1, "the draw begins in the starting step");
}

/// Property 7 (`CSSubActionHandler::Wait` 0x007A20C0 takes its length on its first call, after the runner has counted
/// that step's time against a length of 0; `CCObject::RunCurrentCommand` 0x0073CB60 then adds each step's time, never
/// past the length): a wait of T ms is not counted in the step that starts it, however long that step, and is over in
/// the step at which the owner's later timer steps sum to T.
#[test]
fn p7_a_wait_counts_the_owners_timer_steps_from_the_step_after_its_first() {
    /// A wait of three quarters of a second and steps of a quarter: times a binary float holds whole.
    const WAIT_SECONDS: f32 = 0.75;
    const STEP_MS: f32 = 250.0;
    /// A wait started in a step of 2 s, then `steps` more steps.
    fn waited(steps: usize) -> (Stage, u32) {
        let (mut s, c) = alone();
        let wait = s.wait(c, WAIT_SECONDS);
        s.give(c, &wait);
        // The starting step is 2 s long: none of it counts.
        s.frame(2000.0);
        for _ in 0..steps {
            s.frame(STEP_MS);
        }
        (s, c)
    }
    // The third step brought the sum to 750 ms: the wait answered 1 in it, and the command ends at the next.
    let (mut s, c) = waited(3);
    assert_eq!(s.current(c), WAIT);
    assert!(s.completes(c).is_empty());
    let (mut s, c) = waited(4);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// Property 7 (`Commands::SheathingStart` 0x007429F0: the wait takes the command's int 1 as its milliseconds, then the
/// draw; `CCObject::RunCurrentCommand` 0x0073CB60 calls what follows a sub-action that answered 1 in the same step with
/// the time it left, and none while the time used is not below the step's, `CMP EBP, EDX / JNC` at 0x0073CBEC): the draw
/// behind a wait of 500 ms begins in the step in which the owner's timer steps pass 500 when the wait leaves some of that
/// step, and in the step after when the wait takes all of it.
#[test]
fn p7_what_follows_a_wait_runs_in_the_step_the_wait_runs_out() {
    /// The Sheathing with a wait, as the engine queues a draw with a delay (`CCCreature::EnterCombat` 0x006ABA40): int 0
    /// the draw, int 1 the ms.
    const WAIT_MS: i32 = 500;
    fn drawing(step_ms: f32) -> (Stage, u32) {
        let (mut s, c) = alone();
        s.w.add_command(
            c,
            CommandData {
                kind: SHEATHING,
                ints: vec![1, WAIT_MS],
                ..CommandData::default()
            },
        );
        // The step that starts the command counts nothing of the wait.
        s.frame(step_ms);
        assert!(s.bodies[&c].sheathed.is_empty(), "not at the start");
        (s, c)
    }
    // Steps of 300 ms: the wait's 500 are reached 200 ms into the third step, and the draw runs in it.
    let (mut s, c) = drawing(300.0);
    s.frame(300.0);
    assert!(s.bodies[&c].sheathed.is_empty(), "not within the wait");
    s.frame(300.0);
    assert_eq!(s.bodies[&c].sheathed.len(), 1, "in the step the wait runs out");
    // Steps of 250 ms: the third step's whole time goes to the wait, and the draw runs at the fourth.
    let (mut s, c) = drawing(250.0);
    s.frame(250.0);
    s.frame(250.0);
    assert!(s.bodies[&c].sheathed.is_empty(), "the wait took the whole step");
    s.frame(250.0);
    assert_eq!(s.bodies[&c].sheathed.len(), 1, "at the step after");
}

/// Property 7 (`CCObject::RunCurrentCommand` 0x0073CB60: a sub-action is called only while the time used is below the
/// step's time, `param_4 <= used` passing every one by, and both start at 0): in a step of 0 ms the command is started
/// and no sub-action is called, so a wait of 0 ms started in such a step answers only at the owner's next step and the
/// command ends at the one after.
#[test]
fn p7_a_step_of_no_time_calls_no_sub_action() {
    let (mut zero, z) = alone();
    // A frame, then a frame of 0 ms, whose step is told a timer step of 0.
    zero.frame(FRAME_MS);
    let draw = zero.cmd(z, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    zero.give(z, &draw);
    zero.frame(0.0);
    assert_eq!(zero.current(z), SHEATHING, "started in the step of 0 ms");
    assert!(zero.bodies[&z].sheathed.is_empty(), "no sub-action called in it");
    zero.frame(FRAME_MS);
    assert_eq!(
        zero.bodies[&z].sheathed.len(),
        1,
        "the wait and the draw run at the next step"
    );
}

/// Property 9 (`Commands::MoveToLocationStart` 0x00745630 sets the owner's byte +0x421 for the command's flag 10;
/// `Commands::MoveToLocationEnd` 0x00746D60 reads the byte before the shared end and calls the owner's slot +0x140 with
/// 0 after it, whatever the result): a creature's move with bDeactivateAtEnd leaves it inactive after a clear's end.
#[test]
fn p9_a_move_that_deactivates_at_its_end_leaves_the_owner_inactive_after_a_clear() {
    let (mut s, c) = alone();
    let here = crate::test_support::location_cell(&mut s.w);
    let walk = s.cmd(c, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(1)]).remove(0);
    s.give(c, &walk);
    s.frame(FRAME_MS);
    s.clear(c, true);
    assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION));
    assert!(!s.w.get(c).unwrap().active);
    assert!(s.completes(c).iter().any(|&(kind, _)| kind == MOVE_TO_LOCATION));
}

/// Property 10 (`Command::Write` 0x007439C0 writes the type, the static word, the player-issued word and the bag;
/// `Command::Read` 0x00744DF0 reads no sequence number and no signal word, each command made anew from the pool): a
/// save gives the queue back in its order, with each command's type, static and player-issued words and bag, under
/// new sequence numbers and with the signal set.
#[test]
fn p10_a_save_gives_the_queue_back_in_order_under_new_sequence_numbers() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 2.5);
    let turn = s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0);
    s.add(c, &wait, 0, 1, 0);
    s.add(c, &turn, 0, 0, 0);
    assert!(queue_player_command(
        &mut s.functions(),
        c,
        CommandData {
            kind: WAIT,
            floats: vec![7.5],
            silent: true,
            ..CommandData::default()
        },
        false,
    ));
    s.queued();
    let before: Vec<CommandData> = s.w.get(c).unwrap().commands.iter().cloned().collect();
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    assert!(current.is_none() && subs.is_none());
    let (mut loaded, d) = alone();
    loaded.w.load_commands(d, None, &queue, None);
    let after: Vec<CommandData> = loaded.w.get(d).unwrap().commands.iter().cloned().collect();
    assert_eq!(after.len(), 3);
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(
            (a.kind, a.is_static, a.player_issued, &a.floats, &a.ints),
            (b.kind, b.is_static, b.player_issued, &b.floats, &b.ints)
        );
        assert!(!a.silent, "the signal word is 1 after a load");
    }
    let mut ids: Vec<u64> = after.iter().map(|a| a.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 3, "each has a sequence number of its own");
    assert_eq!(loaded.waiting(d), [WAIT, TURN, WAIT]);
    assert_eq!(loaded.current(d), 0, "no start handler runs in the load");
}

/// Property 10 (`SubAction::Write` 0x00743C70 writes the time spent and the length; `CurrentActionQueue::Read`
/// 0x00747100 appends each saved sub-action as it was and runs no start handler): a wait saved under way comes back
/// under way and is over once the owner's timer steps sum to what was left of it. The body says nothing of it: the list is
/// the save's.
#[test]
fn p10_a_wait_saved_under_way_goes_on_for_what_was_left_of_it() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 1.0);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(300.0);
    s.frame(300.0);
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    let subs = subs.expect("the list of the command under way");
    assert!(queue.is_empty());
    assert_eq!(
        subs.iter()
            .map(|s| (s.kind, s.elapsed_ms, s.length_ms))
            .collect::<Vec<_>>(),
        [(SUBACTION_WAIT, 600, 1000)]
    );
    let (mut loaded, d) = alone();
    loaded.w.load_commands(d, current.as_ref(), &queue, Some(subs));
    assert_eq!(loaded.current(d), WAIT, "current at once, with no step");
    // 400 ms are left: two steps of 100 and 300 ms reach them at most, and the end comes at a step after the one that
    // reaches them.
    loaded.frame(100.0);
    loaded.frame(300.0);
    assert!(loaded.completes(d).is_empty(), "not ended within two steps");
    loaded.frame(100.0);
    loaded.frame(100.0);
    assert_eq!(loaded.completes(d), [(WAIT, SUCCESSFUL)]);
}

/// Property 10 (`SubAction::Write` 0x00743C70 writes every sub-action of the list; `CurrentActionQueue::Read`
/// 0x00747100 appends them): a command saved with any sub-action list comes back as the command under way with that
/// list. Here an attack saved on its approach, its list the approach and the command's own step (`Commands::AttackStart`
/// 0x00742FD0).
#[test]
fn p10_a_command_saved_mid_way_comes_back_under_way_with_its_sub_action_list() {
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    assert!(queue.is_empty(), "the command under way is not a queued one");
    assert_eq!(current.map(|c| i32::from(c.kind)), Some(ATTACK));
    assert!(subs.is_some_and(|list| !list.is_empty()));
}

/// The jump (`Commands::JumpToLocationStart` 0x00742770 adds sub-action 33 with the byte 0; `CSSubActionHandler::
/// JumpToLocation` 0x007A4100 places the owner and answers 1): the owner stands at the place in the step that starts
/// the command, and the command ends with result 1 at the next.
#[test]
fn a_jump_places_its_owner_in_the_step_that_starts_it() {
    const THERE: Vec3 = Vec3::new(4.0, 3.0, 0.0);
    let (mut s, c) = alone();
    s.bodies.get_mut(&c).unwrap().landing = Some(THERE);
    let place = Location {
        area: s.area,
        position: THERE,
        ..Location::empty()
    };
    let place = s.functions().keep_location(place);
    let jump = s.cmd(c, COMMAND_JUMP_TO_LOCATION, &[place]).remove(0);
    s.give(c, &jump);
    s.frame(FRAME_MS);
    assert_eq!(s.w.get(c).unwrap().position, THERE);
    assert_eq!(s.current(c), JUMP_TO_LOCATION);
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
}

/// The weapon switch (`Commands::SwitchWeaponSetsStart` 0x00743570 adds sub-action 22 with the byte 1, and the draw only
/// when the weapons are drawn; `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0 switches and answers 1): the set is the
/// new one in the step that starts the command, and with weapons sheathed the command ends with result 1 at the next.
#[test]
fn a_weapon_switch_changes_the_set_in_the_step_that_starts_it() {
    let (mut s, c) = alone();
    let switch = s.cmd(c, COMMAND_SWITCH_WEAPON_SET, &[I(1)]).remove(0);
    s.give(c, &switch);
    s.frame(FRAME_MS);
    let set =
        s.w.get(c)
            .unwrap()
            .state
            .get(crate::world::state::object::WEAPON_SET)
            .copied();
    assert_eq!(set, Some(1));
    assert_eq!(s.current(c), SWITCH_WEAPON_SETS);
    assert!(s.bodies[&c].sheathed.is_empty(), "sheathed: no draw follows");
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)]);
}

/// The talk (`Commands::StartConversationStart` 0x007452A0 adds the approach and sub-action 12; `CSSubActionHandler::
/// Talk` 0x007A3700 answers 0 on its first call, and on its next runs the dialogue event, type 18, at once on the
/// target's script with the speaker its creator and answers 1): a speaker in reach waits one step, the target is given
/// the event in the next, and the command ends with result 1 at the one after.
#[test]
fn a_talk_waits_one_step_then_gives_the_target_the_dialogue_event() {
    const DIALOGUE: i32 = crate::game::carry_out::EVENT_TYPE_DIALOGUE;
    let (mut s, c) = alone();
    let target = s.creature(Vec3::new(1.0, 0.0, 0.0));
    let talk = s
        .cmd(c, COMMAND_START_CONVERSATION, &[O(target), Value::Resource("d".into())])
        .remove(0);
    s.give(c, &talk);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), START_CONVERSATION);
    assert!(s.queued().iter().all(|(_, e)| e.kind != DIALOGUE), "one step's wait");
    s.frame(FRAME_MS);
    let said: Vec<(u32, u32)> = s
        .queued()
        .into_iter()
        .filter(|(_, e)| e.kind == DIALOGUE)
        .map(|(to, e)| (to, e.creator))
        .collect();
    assert_eq!(said, [(target, c)]);
    assert_eq!(
        s.current(c),
        START_CONVERSATION,
        "its last sub-action answered 1 in this step"
    );
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(START_CONVERSATION, SUCCESSFUL)]);
}

/// The talk's failure (`CSSubActionHandler::Talk` 0x007A3700 answers -1 for a target gone or dead, on any call): a
/// target that dies in the talk's one step of waiting is given no event, and the command fails with -1.
#[test]
fn a_talk_to_a_target_that_died_in_its_step_of_waiting_fails_with_minus_one() {
    const DIALOGUE: i32 = crate::game::carry_out::EVENT_TYPE_DIALOGUE;
    let (mut s, c) = alone();
    let target = s.creature(Vec3::new(1.0, 0.0, 0.0));
    let talk = s
        .cmd(c, COMMAND_START_CONVERSATION, &[O(target), Value::Resource("d".into())])
        .remove(0);
    s.give(c, &talk);
    s.frame(FRAME_MS);
    set_health(&mut s.w, target, 0.0);
    s.frame(FRAME_MS);
    let events = s.queued();
    assert!(events.iter().all(|(_, e)| e.kind != DIALOGUE));
    let ends: Vec<(i32, i32)> = events
        .iter()
        .filter(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE)
        .map(|(_, e)| (e.ints[0], e.ints[1]))
        .collect();
    assert_eq!(ends, [(START_CONVERSATION, crate::game::combat::attack::FAILED)]);
}

/// A scripted animation (`Commands::PlayAnimationStart` 0x00744870 adds sub-action 37 with the byte +4 set unless the
/// command's flag 7 is, 0x0074497B, and no script constructor sets the flag): a soft clear leaves it under way, a hard
/// clear ends it with -2.
#[test]
fn a_scripts_animation_gives_way_to_a_hard_clear_only() {
    /// A row the animation table names, and the seconds of the creature's clip for it.
    const ROW: i32 = 640;
    const CLIP_SECONDS: f32 = 5.0;
    let (mut s, c) = alone();
    let table = crate::test_support::TableRows::default().text(
        crate::game::commands::animation::TABLE_ANIMATIONS,
        "AnimName",
        ROW,
        "wave",
    );
    let table: &'static crate::test_support::TableRows = Box::leak(Box::new(table));
    s.data = Some(table);
    s.bodies.get_mut(&c).unwrap().clips.insert(ROW, CLIP_SECONDS);
    let play = s.cmd(c, COMMAND_PLAY_ANIMATION, &[I(ROW), I(1), I(0), I(1)]).remove(0);
    s.give(c, &play);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), PLAY_ANIMATION);
    assert!(!s.w.finished(c), "the clip is under way");
    s.clear(c, false);
    assert_eq!(s.current(c), PLAY_ANIMATION);
    s.clear(c, true);
    assert_eq!(s.current(c), 0);
    assert_eq!(s.completes(c), [(PLAY_ANIMATION, CLEARED)]);
}
