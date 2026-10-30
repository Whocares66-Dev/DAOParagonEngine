//! Commands and locations (dev/plan.md, workstream 6). A command is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_2): what a creature is to do, made by a
//! constructor (`CommandPlayAnimation`, `CommandWait`, `CommandMoveToLocation`, ...) and given
//! with `AddCommand`. Each object keeps a queue and a current command; the host carries the
//! current one out (Paragon's animation and walking) and says how it ended, and the object's
//! script is sent `EVENT_TYPE_COMMAND_COMPLETE` with the command's type and status, as
//! `rules_core` reads it (its integers 0, 1 and 2: type, status, sub-command).
//!
//! A location is ENGINE_STRUCTURE_1: an area, a position and a facing.

use crate::events::{EventData, Queued};
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{Engine, OBJECT_INVALID, Value};
use crate::world::{EngineData, ObjectType, World};

/// The type byte of a location's handle and a command's (ENGINE_STRUCTURE_1 and 2, 0x10 up).
pub const LOCATION: u8 = 0x11;
pub const COMMAND: u8 = 0x12;

/// script.ldf's `COMMAND_TYPE_*` of the commands made here.
pub const JUMP_TO_OBJECT: i32 = 9;
pub const JUMP_TO_LOCATION: i32 = 10;
pub const WAIT: i32 = 13;
pub const PLAY_ANIMATION: i32 = 14;
pub const MOVE_TO_LOCATION: i32 = 20;
pub const MOVE_TO_OBJECT: i32 = 21;
/// More of commands.gda's rows, which script.ldf leaves unnamed.
pub const ATTACK: i32 = 1;
pub const MOVE_AWAY_FROM_OBJECT: i32 = 16;
pub const START_CONVERSATION: i32 = 18;
pub const MOVE_TO_POINTS: i32 = 22;
pub const USE_ABILITY: i32 = 25;
pub const USE_OBJECT: i32 = 31;
pub const INTERACT: i32 = 37;
pub const DEATHBLOW: i32 = 38;
pub const SHEATHING: i32 = 39;
pub const SWITCH_WEAPON_SETS: i32 = 40;
pub const TURN: i32 = 41;
pub const FLY: i32 = 42;
/// commands.gda's `ExecuteEffect` (32): the engine's own command that shows a creature's top effect, queued by the effects'
/// `CCObject::QueueEffectAnimation` (0x006977C0) through `CCObject::QueueExecuteEffect` (0x00695F20): at the front, static.
/// Its start (0x00742B70) adds sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10) for a creature alone; its end is
/// `Commands::ExecuteEffectEnd` (0x00747250). The host carries the sub-action out (paragon's `effect_poses`).
pub const EXECUTE_EFFECT: i32 = 32;
/// script.ldf's COMMAND_TYPE_EQUIP_ITEM and UNEQUIP_ITEM.
pub const EQUIP_ITEM: i32 = 29;
pub const UNEQUIP_ITEM: i32 = 30;

/// script.ldf's `EVENT_TYPE_COMMAND_COMPLETE`.
pub const COMMAND_COMPLETE: i32 = 36;
/// script.ldf's `COMMAND_FAILED_PATH_ACTION_REQUIRED`: the move's path search answered 6, a door in the way.
pub const PATH_ACTION_REQUIRED: i32 = -9;
/// script.ldf's `COMMAND_SUCCESSFUL`, `COMMAND_FAILED_COMMAND_CLEARED`.
pub const SUCCESSFUL: i32 = 1;
pub const CLEARED: i32 = -2;

/// A place: its area, its position in the game's axes, its facing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Location {
    pub area: u32,
    pub position: [f32; 3],
    pub facing: f32,
    /// The orientation vector where it is not the flat unit direction of `facing`, which is all a place made from a facing has
    /// (the exe's `CScriptLocation` holds a vector, DAOLib dev/script_commands/locations.md): `Some` for the default location's
    /// empty vector (0, 0, 0: `IsLocationValid` reads it, `GetOrientationFromLocation` gives it) and for a normalized one with a
    /// z (`SetLocationOrientation`). Every writer of `facing` clears it.
    pub orientation: Option<[f32; 3]>,
}

impl Location {
    /// The exe's default `CScriptLocation` (0x007ABD00): both vectors zero and the area OBJECT_INVALID; its empty orientation
    /// reads back as the facing -90 (the zero vector normalized is (1, 0, 0), locations.md).
    pub fn empty() -> Self {
        Self {
            area: OBJECT_INVALID,
            position: [0.0; 3],
            facing: -90.0,
            orientation: Some([0.0; 3]),
        }
    }
}

/// A sub-action of the command under way as a save keeps it (`SAC1`; the exe's sub-action record, 0x00744FC0): its type,
/// its two bytes, its elapsed and last elapsed milliseconds, its duration (0 untimed), the delay still to spend, and its
/// data's ints. Durations on the creature's own clock, not stamps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subaction {
    pub kind: u32,
    pub flag: bool,
    pub interruptable: u8,
    pub elapsed_ms: i32,
    pub last_ms: i32,
    pub length_ms: i32,
    pub delay_ms: i32,
    pub ints: Vec<i32>,
    /// The data's flags array (saved as 0x4103; the shim's `bools`): flag 0 is the handlers' "set up done" (DAOLib
    /// dev/SAVES.md :98).
    pub flags: Vec<bool>,
}

/// The sub-action types the host resumes (`CSSubActionHandler`'s numbers: DAOLib dev/script_commands/commands.md):
/// a wait (36) and an animation (37). Sub-action 50 is the ability's or attack's COMMAND_PENDING step.
pub const SUBACTION_WAIT: u32 = 36;
pub const SUBACTION_ANIMATION: u32 = 37;
/// The swing (1), the conjure (7) and the move through points (52).
pub const SUBACTION_SWING: u32 = 1;
pub const SUBACTION_CONJURE: u32 = 7;
pub const SUBACTION_MOVE_POINTS: u32 = 52;
pub const SUBACTION_PENDING: u32 = 50;

/// A command: its type and its arguments, each kind by index as the constructor took them (an
/// animation's id, loops, play-next and blend-in; a wait's seconds; a move's location and run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandData {
    /// Which command this is, so `RemoveCommand` finds it in a queue: its sequence number, 1 to 65535
    /// (`World::next_command_id`), 0 for none.
    pub id: u64,
    pub kind: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub location: Option<Location>,
    /// A move through several places (CommandMoveToMultiLocations).
    pub locations: Vec<Location>,
    pub strings: Vec<String>,
    /// Its flags by index, as the exe's parameter block keeps them (`CDataArrays` +0xC: a move's
    /// run in flag 1, ...: DAOLib dev/script_commands/commands.md); none set where none is given.
    pub flags: Vec<bool>,
    /// A static command (the record's +0xC), which `RemoveCommand` does not clear while it is
    /// under way: `CommandFly`'s alone of the constructors (commands.md).
    pub is_static: bool,
}

/// The commands whose start adds no sub-action for an object, so that the exe completes them with
/// COMMAND_RESULT_SUCCESS on the next step, having done nothing (commands.md, "Running a command":
/// `StartNextCommand` 0x0073C7D0 ignores the start's answer, and `StepCommands` 0x0073D320 ends a
/// command with no sub-actions as a success): CommandEquipItem and CommandUnequipItem always (their
/// start, 0x007421D0, is `mov eax,1`); a move to an object that is not there (0x00746F00); and a
/// move through places, a fly, a sheathing, a weapon switch or an ExecuteEffect by anything not a creature; a move to a
/// location by anything not a creature (its start 0x00745630 adds sub-actions only through the
/// object's creature cast, lib-agent-2's reading: its bDeactivateAtEnd never read).
fn starts_empty(world: &World, object: u32, c: &CommandData) -> bool {
    let creature = world
        .get(object)
        .is_some_and(|o| o.kind == crate::world::ObjectType::Creature);
    match c.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || c.objects.first().is_none_or(|&t| world.get(t).is_none()),
        // ExecuteEffect's start (0x00742B70) adds sub-action 51 only through the object's creature cast (its slot 0x10).
        MOVE_TO_LOCATION | MOVE_TO_POINTS | FLY | SHEATHING | SWITCH_WEAPON_SETS | EXECUTE_EFFECT => !creature,
        _ => false,
    }
}

/// commands.gda's number among the m2da tables.
const TABLE_COMMANDS: i32 = 94;

/// script.ldf's `COMMAND_ADDBEHAVIOR_*` (DONTCLEAR, SOFTCLEAR, HARDCLEAR). The exe's 3 is a
/// creature-specific choice (a test of the creature's combat data, +0xC60, not read) that no row
/// of commands.gda has: taken as 0 here.
const ADD_APPEND: i32 = 0;
const ADD_SOFT_CLEAR: i32 = 1;
const ADD_HARD_CLEAR: i32 = 2;

/// Whether a command's running step gives way to a soft clear (its sub-action's byte +4 is 0).
/// A script's PlayAnimation's (sub-action 37, its byte +4 set where the command's flag 7 is not,
/// which no script sets: 0x00744870, lib-agent-2-playanim.md) does not. The start handlers 0x00742950 (wait), 0x00745630,
/// 0x00746F00, 0x007457C0 and 0x00742FD0 (the moves) each set the sub-action's byte +4 = 0 (DAOLib dev/script_commands/
/// commands.md), so a wait and a move give way. Any other kind is left running, as before ([I]: not read; an attack's
/// swing is not interruptible, its approach is, DAOLib dev/TURN_BASED.md, which the world does not tell apart).
fn interruptible(c: &CommandData) -> bool {
    matches!(c.kind, WAIT | MOVE_TO_LOCATION | MOVE_TO_OBJECT | MOVE_TO_POINTS)
}

/// A queue index as the exe reads it: its low 16 bits, unsigned (`movzx ... word`, commands.md:
/// RemoveCommandByIndex, GetCommandByIndex), so -1 is 65535 and 65536 is 0.
fn queue_index(index: i32) -> usize {
    usize::from(index as u16)
}

/// A facing as the exe reads one back from a location's orientation (`GetFacingFromLocation`,
/// `Vector::ToAngle` 0x004EE570: atan2(-x, -y) in degrees, DAOLib dev/script_commands/
/// locations.md): from -180 to 180, 180 itself kept.
pub(crate) fn facing_from(facing: f32) -> f32 {
    let f = facing.rem_euclid(360.0);
    if f > 180.0 { f - 360.0 } else { f }
}

/// Between the engine angle an object and a location keep here (`Object::facing`, `Location::facing`: degrees,
/// orientation (-sin a, cos a), 0 along +y, the exe's `Vector::FromAngle`/`ToAngle` 0x004EAE30, 0x004EE570) and the
/// script facing (bMirrorYAxis TRUE, script.ldf's DIRECTION_*: orientation (-sin a, -cos a), 0 south): each is 180
/// minus the other, from -180 to 180 (DAOLib dev/script_commands/posorient.md, "Two angle conventions"; locations.md).
/// The map is its own inverse.
pub fn mirror_facing(facing: f32) -> f32 {
    facing_from(180.0 - facing)
}

/// Whether a name is a resource's as the exe's check 0x004C55F0 takes it (`GetEventResource`,
/// DAOLib dev/script_commands/events.md): 1 to 32 characters, each a letter, a digit or one of
/// `_ - ( ) .` and space, with a `.` at index 1 or later and at most 3 characters after the last.
fn resource_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=32).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ' ' | '.'))
        && name.rfind('.').is_some_and(|dot| dot >= 1 && name.len() - dot - 1 <= 3)
}

/// #34: a move's flag 1, run (as `flags` holds it; CommandMoveToLocation keeps its run in int 0
/// too).
pub const FLAG_RUN: usize = 1;
/// #34: a move's flag 6, given by the player: the click's move sets it (0x006ADF70, for the
/// controlled creature and each member moved with it), CommandMoveToLocation (559) never (it sets
/// flags 1 and 10 only); the engine's party follow (follow.rs) leaves such a move alone, where it
/// retargets its own or a script's (lib-agent-2's party-rules reading).
pub const FLAG_PLAYER: usize = 6;
/// script.ldf's `EVENT_TYPE_PLAYER_COMMAND_ADDED` (0x5E): a player's order queued (`World::add_command`).
pub const PLAYER_COMMAND_ADDED: i32 = 94;
/// CommandMoveToLocation's flag 10, bDeactivateAtEnd (0x0066F080, lib-agent-2's reading): popped only
/// when the call passes more than 2 arguments, which a compiled call always does here (the
/// machine checks each call's count against script.ldf's 3).
pub const FLAG_DEACTIVATE: usize = 10;

impl CommandData {
    /// Its flag `index`, false where none is given.
    pub fn flag(&self, index: usize) -> bool {
        self.flags.get(index).copied().unwrap_or(false)
    }

    /// Sets its flag `index`, the flags before it kept or false.
    pub fn set_flag(&mut self, index: usize, value: bool) {
        put(&mut self.flags, index, false, value);
    }
}

fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

/// script.ldf's `COMMAND_LOOPING` and `COMMAND_FAILED_INVALID_DATA`.
pub const LOOPING: i32 = 2;
pub const INVALID_DATA: i32 = -3;

/// The animation tables' number among the m2da tables (anim_base and the anim_ files).
const TABLE_ANIMATIONS: i32 = 0;

/// What a PlayAnimation's step asks of the host: to go on, showing an animation from now (none:
/// what shows goes on) and stepping it again in so many seconds (0: the next frame); or to end the
/// command with a status, having asked for an animation first where its first step was untimed (a
/// loop with nLoops -1 is played and ended in one step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationStep {
    Run { play: Option<i32>, seconds: f32 },
    End { status: i32, play: Option<i32> },
}

/// A PlayAnimation under way, as its sub-action (37, `0x007A4390`) runs it, read in the exe by
/// lib-agent-2 (2026-10-18, lib-agent-2-playanim.md). Each step first answers
/// COMMAND_FAILED_INVALID_DATA for an animation 0 or one with no `AnimName` in the animation
/// tables (`0x005CAAF0`, the same for every creature). The first plays the animation, timed by its
/// length: a looping one's (the row's `Type` bit 0) times nLoops, a one-shot's once; a time of 0
/// or less is untimed, the step going on at once. Then, a one-shot ended: with bPlayNext its
/// `TransitionTo` is taken up and timed the same way (a looping one by nLoops), else the command
/// ends with 1; a loop ended: nLoops below 0 ends it with COMMAND_LOOPING (2), so nLoops -1 ends it
/// as soon as the loop is reached, the clip going on looping on the creature (the end handler
/// `0x00746E80` does not stop it, inferred); else with bPlayNext the loop's `TransitionTo` (its
/// exit) is played and timed, else it ends with 1; the play-next tail ended, 1. A creature that
/// lacks a clip has its length 0 in the exe, so the step is untimed. A one-shot with bPlayNext whose
/// row has no TransitionTo plays, then takes up animation 0 and fails the next step's test: -3
/// (the exe's quirk, from the code, not seen in play). Departures: the exe's length with no
/// bPlayNext is `AnimationStepLength`, the clip and what it runs on into up to its first loop
/// (`0x006957A0`), here the clip's own (`length`); and the exe leaves a one-shot's TransitionTo to
/// its animation player, where here the host is asked to play it. Not modelled: the speed (float
/// 3), flag 3's cut, an explicit next animation (int 4) and lead time (int 5), none of which a
/// script gives; the pending deactivation's end (+0x421).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayingAnimation {
    pub animation: i32,
    loops: i32,
    next: bool,
    /// The sub-action's int 3: 0 a one-shot playing, 1 a loop, 2 the play-next tail; none before
    /// the first step.
    phase: Option<u8>,
}

impl PlayingAnimation {
    /// A PlayAnimation command's: its animation, nLoops and bPlayNext (the constructor's ints 0 to
    /// 2 as kept here).
    pub fn new(c: &CommandData) -> Self {
        let int = |i: usize| c.ints.get(i).copied().unwrap_or(0);
        Self {
            animation: int(0),
            loops: int(1),
            next: int(2) != 0,
            phase: None,
        }
    }

    /// One step, at the command's start and each time the last one's time is up; `length` the
    /// seconds of the creature's clip of an animation (0 for one it lacks).
    pub fn step(&mut self, data: &dyn crate::game::Data, length: &dyn Fn(i32) -> f32) -> AnimationStep {
        let has_row = |a: i32| {
            a != 0
                && data
                    .m2da_string(TABLE_ANIMATIONS, "AnimName", a, "")
                    .is_some_and(|n| !n.is_empty())
        };
        let looping = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", a, "").unwrap_or(0) & 1 != 0;
        let transition = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", a, "").unwrap_or(0);
        if !has_row(self.animation) {
            return AnimationStep::End {
                status: INVALID_DATA,
                play: None,
            };
        }
        let mut play = None;
        if self.phase.is_none() {
            let (phase, seconds) = if looping(self.animation) {
                (1, length(self.animation) * self.loops as f32)
            } else {
                (0, length(self.animation))
            };
            self.phase = Some(phase);
            play = Some(self.animation);
            if seconds > 0.0 {
                return AnimationStep::Run { play, seconds };
            }
        }
        let (phase, seconds) = match self.phase {
            Some(0) if self.next => {
                let t = transition(self.animation);
                self.animation = t;
                if looping(t) {
                    (1, length(t) * self.loops as f32)
                } else {
                    (2, length(t))
                }
            }
            Some(1) if self.loops < 0 => return AnimationStep::End { status: LOOPING, play },
            Some(1) if self.next => {
                self.animation = transition(self.animation);
                (2, length(self.animation))
            }
            _ => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    play,
                };
            }
        };
        self.phase = Some(phase);
        AnimationStep::Run {
            play: (self.animation != 0).then_some(self.animation),
            seconds: seconds.max(0.0),
        }
    }
}

impl World {
    /// The object's current command, its queue's first taken as current if it had none: what
    /// the host is to carry out. None while the current command's sub-actions are done
    /// (`finished`): it waits for the object's next step to end it, and nothing is begun behind it
    /// before then (only `CCObject::StepCommands` 0x0073D320 starts a command, through
    /// `StartNextCommand` 0x0073C7D0, after its head has ended the finished one). A command whose
    /// start adds no sub-action for the object (`starts_empty`) is made current with none, so it
    /// ends with COMMAND_SUCCESSFUL at the next step (DAOLib dev/script_commands/commands.md, "A start
    /// handler that adds no sub-actions"), and None is answered.
    pub fn start_next(&mut self, object: u32) -> Option<&CommandData> {
        if self.finished(object) {
            return None;
        }
        let o = self.get_mut(object)?;
        if o.current.is_none() {
            let next = o.commands.pop_front()?;
            if starts_empty(self, object, &next) {
                let step = self.step;
                let o = self.get_mut(object)?;
                o.finished = Some((next.id, step));
                o.current = Some(next);
                return None;
            }
            // A creature's move to a location with bDeactivateAtEnd: the deactivation pending from its
            // start (0x00745770, its byte +0x421 set after the sub-actions are added), so it answers
            // inactive while it walks (Object::is_active).
            let pending = next.kind == MOVE_TO_LOCATION && next.flag(FLAG_DEACTIVATE);
            // An attack's start (0x00742FD0) writes its target at the creature's combat data +4 (GetAttackTarget)
            // before anything is queued; only for a creature, and a target that names an object.
            let target = (next.kind == ATTACK).then(|| next.objects.first().copied()).flatten();
            let target = target.filter(|&t| self.get(t).is_some());
            let o = self.get_mut(object)?;
            if let Some(t) = target.filter(|_| o.kind == crate::world::ObjectType::Creature) {
                o.creature.attack_target = Some(t);
            }
            o.deactivating |= pending;
            o.current = Some(next);
        }
        self.get(object)?.current.as_ref()
    }

    /// The next step with no scripts to run (a test, a host without them): `World::step` moved on and the finished
    /// commands ended (`events::end_finished_commands`), their COMMAND_COMPLETEs left queued.
    pub fn advance_step(&mut self) {
        self.step += 1;
        crate::events::end_finished_commands(self, None, None);
    }

    /// Whether the object's current command has all its sub-actions done (`complete` with COMMAND_SUCCESSFUL, or a start
    /// that added none) and waits for its next step to end it.
    pub fn finished(&self, object: u32) -> bool {
        self.get(object).is_some_and(|o| {
            o.current
                .as_ref()
                .is_some_and(|c| o.finished.is_some_and(|(id, _)| id == c.id))
        })
    }

    /// The object's current command while it still has sub-actions to run: none for a finished one (`finished`), which
    /// the host is not to carry out again.
    pub fn under_way(&self, object: u32) -> Option<&CommandData> {
        if self.finished(object) {
            return None;
        }
        self.get(object)?.current.as_ref()
    }

    /// The head of the object's step (`CCObject::StepCommands` 0x0073D320, 0x0073D360-0x0073D377): a current command with
    /// no sub-action left (its record's +0x14 == 0), finished at an earlier step, is taken off for its end with
    /// success. The step runs only for an active object (its byte +0x2C5, tested at the function's head) whose update
    /// runs (`update_held`: CCCreature::Update, 0x006BE958 its last call, returns early for a conversation's frozen and
    /// in a held world; every object kind's update, slot 87, calls it: CCPlaceable 0x0074DA40, CCItem 0x00752B40,
    /// CCTrigger 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0), so a finished command of an inactive or held object stays current until its update runs again.
    pub(crate) fn take_finished(&mut self, object: u32) -> Option<CommandData> {
        let step = self.step;
        let held = self.update_held(object);
        let o = self.get_mut(object)?;
        let (id, at) = o.finished?;
        if !o.active || held || at >= step || o.current.as_ref().map(|c| c.id) != Some(id) {
            return None;
        }
        o.finished = None;
        o.current.take()
    }

    /// EVENT_TYPE_PLAYER_COMMAND_ADDED (94) queued to `object` for a player's command of `kind` (QueueCommand 0x0073CD10).
    pub(crate) fn player_command_added(&mut self, object: u32, kind: i32) {
        let mut event = crate::events::EventData::new(PLAYER_COMMAND_ADDED);
        event.target = object;
        event.ints = vec![kind];
        let at = self.now;
        self.queue(crate::events::Queued {
            at,
            event,
            script: None,
        });
    }

    /// Gives an object a command at the back of its queue, as `AddCommand` does; false for no
    /// such object.
    pub fn add_command(&mut self, object: u32, mut command: CommandData) -> bool {
        command.id = self.next_command_id();
        // CCObject::QueueCommand (0x0073CD10, 0x0073CD57..0x0073CDD1) raises EVENT_TYPE_PLAYER_COMMAND_ADDED (94) when the
        // command is the player's (its +0x10, which QueuePlayerCommand 0x0073D060 sets: FLAG_PLAYER here): to the ordered
        // creature, int 0 the command's type, before the add behaviour is applied (DAOLib dev/PARTY.md under
        // ON_ORDER_RECEIVED). player_core:879-883 plays the ORDER_RECEIVED soundset line for it.
        if command.flag(FLAG_PLAYER) && self.get(object).is_some() {
            self.player_command_added(object, command.kind);
        }
        match self.get_mut(object) {
            Some(o) => {
                let ability = (command.kind == USE_ABILITY && o.kind == crate::world::ObjectType::Creature)
                    .then(|| command.ints.first().copied().unwrap_or(0));
                o.commands.push_back(command);
                if let Some(ability) = ability {
                    self.queued_abilities.push((object, ability));
                }
                true
            }
            None => false,
        }
    }

    /// A saved game's load puts an object's saved commands back (the common object read, 0x00698ED0, only on a saved
    /// game's load: DAOLib dev/SAVES.md :92). The queue is appended in order, each command with a new id (the saved id
    /// is never read: 0x00744DF0), none started. The command that was under way (the action queue's, never in the
    /// queue: :98) goes back as `current` with its sub-actions where they were (0x00747100: raw, the start handler not
    /// called), for the host to resume from them (`Object::resumed`). With `resumed` none (a save of Paragon's own,
    /// which keeps no sub-actions) it begins again at the front of the queue instead. The object's own commands are
    /// replaced; false for no such object.
    pub fn restore_commands(
        &mut self,
        object: u32,
        current: Option<CommandData>,
        queue: Vec<CommandData>,
        resumed: Option<Vec<Subaction>>,
    ) -> bool {
        let resume = current.is_some().then_some(resumed).flatten();
        let (current, queue) = match (current, &resume) {
            (Some(c), Some(_)) => (Some(c), queue),
            (Some(c), None) => (None, std::iter::once(c).chain(queue).collect()),
            (None, _) => (None, queue),
        };
        let mut ids: Vec<u64> = queue.iter().chain(&current).map(|_| self.next_command_id()).collect();
        let step = self.step;
        let Some(o) = self.get_mut(object) else { return false };
        let mut give = |mut c: CommandData| {
            c.id = ids.remove(0);
            c
        };
        o.current = current.map(&mut give);
        o.commands = queue.into_iter().map(&mut give).collect();
        // A command saved with no sub-action left (its own finished one, or one whose last answered 1 before the save) is
        // ended by the object's first step, as StepCommands' head ends it (0x0073D360): finished before this step.
        o.finished = None;
        if let (Some(c), Some([])) = (o.current.as_ref(), resume.as_deref()) {
            o.finished = Some((c.id, step.saturating_sub(1)));
            o.resumed = None;
        } else {
            o.resumed = resume;
        }
        // An attack's start writes its target (0x00742FD0), which the resumed command does not run.
        let target = o
            .current
            .as_ref()
            .filter(|c| c.kind == ATTACK)
            .and_then(|c| c.objects.first().copied());
        if let Some(t) = target.filter(|&t| self.get(t).is_some())
            && let Some(o) = self.get_mut(object)
            && o.kind == crate::world::ObjectType::Creature
        {
            o.creature.attack_target = Some(t);
        }
        true
    }

    /// The other writers of a creature's combat data +4 (GetAttackTarget; DAOLib dev note on the attack target, read in the
    /// exe): the UseAbility step (0x00743F50, store 0x00744204) once its checks pass, the target object or none for a
    /// ground-target ability, and a self-cast keeps the old value.
    pub fn ability_target_written(&mut self, user: u32, target: u32) {
        if target == user {
            return;
        }
        let target = Some(target).filter(|&t| self.get(t).is_some());
        if let Some(o) = self
            .get_mut(user)
            .filter(|o| o.kind == crate::world::ObjectType::Creature)
        {
            o.creature.attack_target = target;
        }
    }

    /// The end of a UseAbility (0x00746BA0, store 0x00746D32): a creature of the party (byte +0xC95) that is not in the
    /// combat state is left with no target.
    pub fn ability_target_ended(&mut self, user: u32) {
        let out_of_combat = self
            .get(user)
            .is_some_and(|o| o.state.get("combat_state").copied().unwrap_or(0) != 1);
        if out_of_combat
            && crate::party::in_party(self, user)
            && let Some(o) = self.get_mut(user)
        {
            o.creature.attack_target = None;
        }
    }

    /// The combat record's method (0x007C3490, called from `CCCreature::Update` at 0x006BE7FF; it writes [this+4] = -1 at
    /// 0x007C34B2): a target that is gone or dead is put back to none.
    pub fn validate_attack_targets(&mut self) {
        let stale: Vec<u32> = self
            .ids()
            .into_iter()
            .filter(|&id| {
                self.get(id)
                    .and_then(|o| {
                        o.creature
                            .attack_target
                            .filter(|_| o.kind == crate::world::ObjectType::Creature)
                    })
                    .is_some_and(|t| self.get(t).is_none() || self.is_dead(t))
            })
            .collect();
        for id in stale {
            if let Some(o) = self.get_mut(id) {
                o.creature.attack_target = None;
            }
        }
    }

    /// Whether an object is doing nothing and has nothing queued.
    pub fn idle(&self, object: u32) -> bool {
        self.get(object)
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
    }

    /// The answer of the current command's last sub-action, as `CCObject::RunCurrentCommand` (0x0073CB60) returns it to
    /// `CCObject::StepCommands` (0x0073D320; DAOLib dev/script_commands/commands.md, "Running a command", checked by
    /// lib-agent-2):
    /// - COMMAND_SUCCESSFUL (1), the last sub-action done and off the list: nothing ends now. The command stays current
    ///   (`finished`) until the head of the object's next step ends it with `ClearCurrentCommand(1, 1, 1, 0)`
    ///   (`events::end_finished_commands`), after that frame's events (World_Update 0x0064B010 runs AIMaster::Update
    ///   0x0064AF00 before the objects' updates); a clear before then (ClearAllCommands, RemoveCommand, a command queued
    ///   in front with a clear) ends it with COMMAND_FAILED_COMMAND_CLEARED instead. RunCurrentCommand has one caller
    ///   (0x0073D3AC) and never clears the command itself.
    /// - Any other status, a failure: the command ends at once, in the same step (0x0073D3C3-0x0073D436:
    ///   `ClearCurrentCommand(result, 1, 1, 0)`), and its COMMAND_COMPLETE is sent.
    pub fn complete(&mut self, object: u32, status: i32) {
        if status == SUCCESSFUL {
            let step = self.step;
            // A command finished already keeps the step that finished it.
            if let Some(o) = self.get_mut(object)
                && let Some(id) = o.current.as_ref().map(|c| c.id)
                && o.finished.is_none_or(|(done, _)| done != id)
            {
                o.finished = Some((id, step));
            }
            return;
        }
        let Some(o) = self.get_mut(object) else { return };
        let Some(done) = o.current.take() else { return };
        self.command_ended(object, &done, status, true);
    }

    /// The status a move that found no path ends with: `PATH_ACTION_REQUIRED` where the search answered 6 and noted
    /// a blocker (`path_blockers`), else `COMMAND_FAILED_INVALID_PATH` (-4).
    pub fn no_path_status(&self, object: u32) -> i32 {
        if self.path_blockers.contains_key(&object) {
            PATH_ACTION_REQUIRED
        } else {
            -4
        }
    }

    /// Ends the command under way for want of a path: [`World::no_path_status`].
    pub fn complete_no_path(&mut self, object: u32) {
        let status = self.no_path_status(object);
        self.complete(object, status);
    }

    /// Clears an object's queue and the command under way, which completes as cleared, as the
    /// scripts' ClearAllCommands does (for the host's own orders, a player's click or the remote
    /// control).
    pub fn clear_all_commands(&mut self, object: u32) {
        let Some(o) = self.get_mut(object) else { return };
        o.commands.clear();
        if let Some(c) = o.current.take() {
            self.command_ended(object, &c, CLEARED, false);
        }
    }

    /// `ClearAllCommands(1, 0)`, the hard clear, as the engine runs it on a creature taken out of its area
    /// (`CCCreature::RemoveFromArea` 0x006B6E60, slot 0xFC): the queued commands not static freed, the command under way
    /// ended as cleared (COMMAND_COMPLETE with -2) unless static (`Functions::clear`'s hard case). Whether there was
    /// anything to clear.
    pub fn clear_all_commands_hard(&mut self, object: u32) -> bool {
        let Some(o) = self.get_mut(object) else { return false };
        let queued = o.commands.len();
        o.commands.retain(|c| c.is_static);
        let current = o.current.take_if(|c| !c.is_static);
        let had = o.commands.len() < queued || current.is_some();
        if let Some(c) = current {
            self.command_ended(object, &c, CLEARED, false);
        }
        had
    }

    /// A command taken off as under way ended: `command_completed`, then a pending deactivation
    /// carried out. Lib-agent-2's reading of the move's end (0x00746D60; MoveToMultiLocations' end
    /// 0x00746DC0 chains to it): the byte +0x421 is read first, whatever the result (arrival, a
    /// failure, or a clear's -2); the shared end sends COMMAND_COMPLETE; then, the byte set, the
    /// direct SetActive(false) (slot +0x140, no animation): the mark cleared, the object made
    /// inactive and ClearAllCommands(1, 1) run, the rest of its queue dropped; a creature in the
    /// active party only has its mark cleared (CCCreature 0x006B5D90, IsFollower). A failure also
    /// stops the creature first (0x006A2A20): the host's walk stops with the failure it reports.
    /// A stale mark, from an animated SetObjectActive(FALSE), would deactivate at such an end too;
    /// that animated path is not modelled here, so only a move with the flag sets one.
    ///
    /// The order against COMMAND_COMPLETE, which Paragon always queues: on arrival or failure
    /// (`immediate`) the exe runs the event at once, inside the end and before the deactivation,
    /// and the deactivation's clear then drops whatever the handler queued. Here the deactivation
    /// comes first and the handler runs later in the dispatch, so it sees the creature inactive
    /// (where the exe's sees it active with the mark, which `GetObjectActive` answers FALSE all the
    /// same) and the commands it queues are dropped after it runs (`deactivated_at_end`,
    /// events::dispatch); commands other scripts give it in between are kept, as they would come
    /// after the exe's deactivation. On a clear the exe queues the event and deactivates first, as
    /// here; whether it delivers that event to the creature now inactive is not read (here it is).
    pub(crate) fn command_ended(&mut self, object: u32, done: &CommandData, status: i32, immediate: bool) {
        let pending =
            matches!(done.kind, MOVE_TO_LOCATION | MOVE_TO_POINTS) && self.get(object).is_some_and(|o| o.deactivating);
        self.command_completed(object, done, status);
        if !pending {
            return;
        }
        let member = crate::party::in_party(self, object);
        let Some(o) = self.get_mut(object) else { return };
        o.deactivating = false;
        if member {
            return;
        }
        o.active = false;
        // ClearAllCommands(1, 1): nothing is under way now; what waits is dropped, silently (its
        // treatment of queued commands is not read).
        o.commands.clear();
        if immediate {
            self.deactivated_at_end.insert(object, (done.kind, status));
        }
    }

    /// A command ended (the exe's shared end, 0x00746900, which every end handler chains to):
    /// kept as the object's previous command (`GetPreviousCommand`), whether it completed, failed
    /// or was cleared (commands.md); then COMMAND_COMPLETE (`Commands::SendCommandComplete`
    /// 0x00743DD0, DAOLib dev/COMBAT.md and dev/ABILITIES.md): object 0 the object itself, object 1
    /// the command's own object 0 (none for a command without objects), int 0 the command's type,
    /// 1 the status, 2 the ability for a use-ability command, else 0. Object 1 is what `rules_core`
    /// hands the AI as the last target of an attack or an ability (`GetEventObject(ev, 1)`), so the
    /// controlled creature's partial AI attacks it again after each swing (#294).
    pub(crate) fn command_completed(&mut self, object: u32, done: &CommandData, status: i32) {
        // The end handlers of the commands' table (0x00747480), run by every end, a clear's too (`Commands::End` from
        // ClearCurrentCommand 0x0073C730): UseAbility's (0x00746BA0, store 0x00746D32) clears a party member's target out
        // of combat; ExecuteEffect's (`Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900)
        // resets the cast record (`CastRecord::Reset` 0x00695420, at 0x00746AB8). EndShared resets it at every command's
        // end for a creature (DAOLib spells_combat.md, "Reset at every command's end"); inferred: here only a 32's, as
        // before, the other commands' resets not yet weighed against what reads the record after a use's end.
        if done.kind == USE_ABILITY {
            self.ability_target_ended(object);
        }
        if done.kind == EXECUTE_EFFECT {
            crate::ability::reset_cast_record(self, object);
        }
        if let Some(o) = self.get_mut(object) {
            o.previous = Some(done.clone());
        }
        let mut event = EventData::new(COMMAND_COMPLETE);
        event.creator = object;
        event.target = object;
        let third = if done.kind == USE_ABILITY {
            done.ints.first().copied().unwrap_or(0)
        } else {
            0
        };
        event.ints = vec![done.kind, status, third];
        // SetObject(0, the owner) and SetObject(1, the command's object 0 when it has any, else -1).
        event.objects = vec![
            object,
            done.objects.first().copied().unwrap_or(OBJECT_INVALID),
            OBJECT_INVALID,
        ];
        if status == PATH_ACTION_REQUIRED {
            event.objects[2] = self.path_blockers.get(&object).copied().unwrap_or(OBJECT_INVALID);
        }
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }
}

impl Functions<'_> {
    pub(crate) fn keep_location(&mut self, l: Location) -> Value {
        let id = self.world.keep(EngineData::Location(l));
        Value::Engine(Engine { kind: LOCATION, id })
    }

    /// Keeps a command and returns its handle. A new one (a constructor's) is given its sequence
    /// number here (`CommandPool::New` 0x007468C0); a copy of one (a getter's, a setter's) keeps
    /// its own, as the exe's copies do, so `RemoveCommand` finds it. A null command (type 0, as a
    /// getter gives for none) has none.
    fn keep_command(&mut self, mut c: CommandData) -> Value {
        if c.id == 0 && c.kind != 0 {
            c.id = self.world.next_command_id();
        }
        let id = self.world.keep(EngineData::Command(c));
        Value::Engine(Engine { kind: COMMAND, id })
    }

    pub(crate) fn pop_location(&mut self, m: &mut Machine) -> Result<Location, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: LOCATION, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => Location::empty(),
            }),
            v => Err(format!("a location wanted, {v:?} found")),
        }
    }

    fn pop_command(&mut self, m: &mut Machine) -> Result<CommandData, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: COMMAND, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Command(c)) => c.clone(),
                _ => CommandData::default(),
            }),
            v => Err(format!("a command wanted, {v:?} found")),
        }
    }

    /// A command or location function, by its number (one `arity` lists), called with `args` arguments.
    pub(crate) fn command_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            // Locations and places.
            17 => {
                // GetFacing (0x00655090, DAOLib dev/script_commands/posorient.md): with bMirrorYAxis EXACTLY 1 (the
                // default) the orientation's y is mirrored before ToAngle, so the script facing is 180 minus the
                // engine angle, from -180 to 180; any other value gives the engine angle itself. An id not found
                // gives -1.0.
                let object = m.pop_object()?;
                let mirror = m.pop_int()?;
                m.push(Value::Float(self.world.get(object).map_or(-1.0, |o| {
                    if mirror == 1 {
                        mirror_facing(o.facing)
                    } else {
                        facing_from(o.facing)
                    }
                })));
            }
            18 => {
                // SetFacing (0x006551D0, posorient.md): bMirrorYAxis EXACTLY 1 takes a script facing (FromAngle, y
                // mirrored), else the engine angle. An active creature turns over time (the facing apply 0x00655170
                // through SetDesiredFacing 0x00A638B0, state 4); here it is at once, [I]: the host's walker takes the
                // facing the moment the object is placed.
                let object = m.pop_object()?;
                let facing = m.pop_float()?;
                let mirror = m.pop_int()?;
                if let Some(o) = self.world.get_mut(object) {
                    o.facing = if mirror == 1 {
                        mirror_facing(facing)
                    } else {
                        facing_from(facing)
                    };
                }
                self.world.place(object);
            }
            21 => {
                let object = m.pop_object()?;
                m.push_vector(self.world.get(object).map_or([0.0; 3], |o| o.position));
            }
            41 => {
                let x = m.pop_float()?;
                let y = m.pop_float()?;
                let z = m.pop_float()?;
                m.push_vector([x, y, z]);
            }
            454 => {
                let area = m.pop_object()?;
                let position = m.pop_vector()?;
                let facing = m.pop_float()?;
                // Location (posorient/locations.md): the orientation is the script facing's (-sin a, -cos a), kept
                // here as the engine angle.
                let v = self.keep_location(Location {
                    area,
                    position,
                    facing: mirror_facing(facing),
                    orientation: None,
                });
                m.push(v);
            }
            455 => {
                // IsLocationValid (0x0065AE20, DAOLib dev/script_commands/locations.md): its area
                // must be an area (GetAreaById), and a location at (0, 0, 0) with an empty
                // orientation (magnitude exactly 0) is not valid either: only a location whose orientation is held empty
                // (`Location::empty`, a default one, GetEventLocation's) has that, and a nonzero position or any facing
                // does not.
                let l = self.pop_location(m)?;
                let empty = l.position == [0.0; 3] && l.orientation == Some([0.0; 3]);
                let valid = !empty && self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
                m.push(Value::Int(valid.into()));
            }
            457 => {
                let object = m.pop_object()?;
                let l = self.world.get(object).map_or(
                    Location {
                        area: OBJECT_INVALID,
                        ..Location::default()
                    },
                    |o| Location {
                        area: o.area,
                        position: o.position,
                        facing: o.facing,
                        orientation: None,
                    },
                );
                let v = self.keep_location(l);
                m.push(v);
            }
            458 => {
                // SetLocation (0x0065B3B0, locations.md): at once, not a command; none is queued or
                // cleared, the place not checked for walkable ground. The area changes only to an
                // area: a location whose area is not one (OBJECT_INVALID, a creature's id) still
                // places the object, at its position and facing, in the area it is in. SPAWN is not
                // SetLocation's: the add-to-area (0x006B6BC0) raises it before it calls SetLocation
                // (0x006B6C9C), on the first entry alone (World::add_to_area; DAOLib
                // dev/LOAD_EVENTS.md "SPAWN at the first entry").
                let object = m.pop_object()?;
                let l = self.pop_location(m)?;
                let to_area = self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
                let changed = to_area && self.world.get(object).is_some_and(|o| o.area != l.area);
                if let Some(o) = self.world.get_mut(object) {
                    if to_area {
                        o.area = l.area;
                    }
                    (o.position, o.facing) = (l.position, l.facing);
                }
                self.world.place(object);
                // A creature changing area is added to the new one (0x006B6BC0), which carries the areas of effect
                // attached to it; one set where it stands is not (aoe.rs `carry_attached`).
                if changed {
                    self.carry_attached(object);
                }
            }
            459 => {
                let l = self.pop_location(m)?;
                m.push_vector(l.position);
            }
            461 => {
                let l = self.pop_location(m)?;
                m.push(Value::Object(l.area));
            }
            463 => {
                // GetFacingFromLocation (0x0065B630, locations.md): the facing read back from the
                // orientation, so from -180 to 180 (a 270 given reads back as -90), not as given.
                let l = self.pop_location(m)?;
                m.push(Value::Float(mirror_facing(l.facing)));
            }
            // The queue.
            533 => {
                let object = m.pop_object()?;
                let mut c = self.pop_command(m)?;
                let front = m.pop_int()? != 0;
                // The handler overwrites the command's static word with bStatic (0x0066E19B,
                // commands.md): a constructor's static (Deathblow's, Fly's) holds only when the
                // script passes TRUE, and UT_ExitDestroy's walk-out is static by it.
                c.is_static = m.pop_int()? != 0;
                let behaviour = m.pop_int()?;
                let added = self.world.get_mut(object).is_some() && c.kind != 0;
                if added {
                    // QueueCommand (0x0073CD10, read by lib-agent-2, 2026-10-18,
                    // lib-agent-2-playanim.md): the add behaviour first, then the command added.
                    match self.add_behaviour(object, c.kind, behaviour) {
                        ADD_SOFT_CLEAR => _ = self.clear(object, false),
                        ADD_HARD_CLEAR => _ = self.clear(object, true),
                        _ => {}
                    }
                    let o = self.world.get_mut(object).expect("checked above");
                    let ability = (c.kind == USE_ABILITY && o.kind == crate::world::ObjectType::Creature)
                        .then(|| c.ints.first().copied().unwrap_or(0));
                    if front {
                        o.commands.push_front(c);
                    } else {
                        o.commands.push_back(c);
                    }
                    if let Some(ability) = ability {
                        self.world.queued_abilities.push((object, ability));
                    }
                    // QueueCommand's modal check runs at once, inside the add (0x0073CEF3).
                    self.run_queued_ability_checks();
                }
                m.push(Value::Int(added.into()));
            }
            535 => {
                // RemoveCommand (0x0066EB20, commands.md): by the command's sequence number. The
                // command under way with it is cleared (COMMAND_COMPLETE with -2) unless static;
                // else the first queued with it is taken out silently. The exe faults on a null
                // command with a valid object (it reads its number through a null pointer); here
                // nothing is done.
                let object = m.pop_object()?;
                let c = self.pop_command(m)?;
                if c.id == 0 {
                    return Ok(());
                }
                let Some(o) = self.world.get_mut(object) else {
                    return Ok(());
                };
                if o.current.as_ref().is_some_and(|q| q.id == c.id) {
                    if o.current.as_ref().is_some_and(|q| !q.is_static) {
                        let current = o.current.take().expect("checked above");
                        self.world.command_ended(object, &current, CLEARED, false);
                    }
                } else if let Some(i) = o.commands.iter().position(|q| q.id == c.id) {
                    o.commands.remove(i);
                }
            }
            538 => {
                let object = m.pop_object()?;
                let hard = m.pop_int()? != 0;
                let had = self.clear(object, hard);
                m.push(Value::Int(had.into()));
            }
            724 => {
                let object = m.pop_object()?;
                m.push(Value::Int(
                    self.world.get(object).map_or(0, |o| o.commands.len() as i32),
                ));
            }
            539 | 536 => {
                // GetCurrentCommand; GetCommandByIndex (0x0065BFA0, commands.md): the queue alone,
                // index 0 the next waiting, read as its low 16 bits unsigned; a null command past
                // the end, for a negative index or an invalid object.
                let object = m.pop_object()?;
                let index = if command == 536 { Some(m.pop_int()?) } else { None };
                let c = self.world.get(object).and_then(|o| match index {
                    None => o.current.clone(),
                    Some(i) => o.commands.get(queue_index(i)).cloned(),
                });
                let v = self.keep_command(c.unwrap_or_default());
                m.push(v);
            }
            541 => {
                let c = self.pop_command(m)?;
                m.push(Value::Int(c.kind));
            }
            544 | 546 | 550 => {
                let c = self.pop_command(m)?;
                let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                m.push(match command {
                    544 => Value::Int(c.ints.get(index).copied().unwrap_or(0)),
                    546 => Value::Float(c.floats.get(index).copied().unwrap_or(0.0)),
                    _ => Value::Object(c.objects.get(index).copied().unwrap_or(OBJECT_INVALID)),
                });
            }
            716 => {
                let object = m.pop_object()?;
                let result = m.pop_int()?;
                if let Some(o) = self.world.get_mut(object) {
                    o.command_result = result;
                }
            }
            // The constructors.
            569 => {
                let ints = (0..4).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
                let v = self.keep_command(CommandData {
                    kind: PLAY_ANIMATION,
                    ints,
                    ..CommandData::default()
                });
                m.push(v);
            }
            578 => {
                let seconds = m.pop_float()?;
                let v = self.keep_command(CommandData {
                    kind: WAIT,
                    floats: vec![seconds],
                    ..CommandData::default()
                });
                m.push(v);
            }
            559 | 581 => {
                // CommandMoveToLocation (0x0066F080, lib-agent-2's reading): flag 1 bRunToLocation,
                // flag 10 bDeactivateAtEnd, no ints in the exe; int 0 holds the run too, where the
                // host reads it (Paragon's own).
                let l = self.pop_location(m)?;
                let (ints, flags) = if command == 559 {
                    let run = m.pop_int()? != 0;
                    let deactivate = m.pop_int()? != 0;
                    let mut flags = vec![false; FLAG_DEACTIVATE + 1];
                    (flags[FLAG_RUN], flags[FLAG_DEACTIVATE]) = (run, deactivate);
                    (vec![i32::from(run)], flags)
                } else {
                    (Vec::new(), Vec::new())
                };
                let v = self.keep_command(CommandData {
                    kind: if command == 559 {
                        MOVE_TO_LOCATION
                    } else {
                        JUMP_TO_LOCATION
                    },
                    ints,
                    flags,
                    location: Some(l),
                    ..CommandData::default()
                });
                m.push(v);
            }
            560 => {
                // CommandMoveToObject (0x0066F260, commands.md): object 0 the target, flag 1 run,
                // flag 5 bUseOriginalPosition, float 0 the larger of the two ranges, float 1 the
                // minimum. The target is not checked here.
                let target = m.pop_object()?;
                let run = m.pop_int()? != 0;
                let min = m.pop_float()?;
                let original = m.pop_int()? != 0;
                let max = m.pop_float()?;
                let mut flags = vec![false; 6];
                (flags[1], flags[5]) = (run, original);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_OBJECT,
                    floats: vec![max.max(min), min],
                    objects: vec![target],
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            580 => {
                let target = m.pop_object()?;
                let v = self.keep_command(CommandData {
                    kind: JUMP_TO_OBJECT,
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            545 => {
                // SetCommandInt (0x0066ED10, commands.md): set on the handler's own copy, which it
                // then frees, returning nothing: it changes no command at all.
                self.pop_command(m)?;
                m.pop_int()?;
                m.pop_int()?;
            }
            // SetCommandFloat (0x0066EE60, commands.md), SetCommandObject: the command with an
            // argument set, returned. A null command is returned as it is; a negative index
            // clears the floats and the value is lost (CDataArrays::SetFloat 0x00A5B7D0 compares the index
            // unsigned with the size and resizes to index + 1, 0x00534B10 → the vector resize 0x00533920, a size
            // of 0 for -1: commands.md).
            547 | 551 => {
                let mut c = self.pop_command(m)?;
                let value = m.pop()?;
                let index = m.pop_int()?;
                if c.kind != 0 {
                    match (command, value, usize::try_from(index)) {
                        (547, Value::Float(_), Err(_)) => c.floats.clear(),
                        (551, Value::Object(_), Err(_)) => return Err("a negative command index".into()),
                        (547, Value::Float(v), Ok(i)) => put(&mut c.floats, i, 0.0, v),
                        (551, Value::Object(v), Ok(i)) => put(&mut c.objects, i, OBJECT_INVALID, v),
                        (_, v, _) => return Err(format!("SetCommand ({command}) given {v:?}")),
                    }
                }
                let v = self.keep_command(c);
                m.push(v);
            }
            644 => {
                let places = match m.pop()? {
                    Value::Array(_, elements) => elements,
                    v => return Err(format!("a location[] wanted, {v:?} found")),
                };
                let mut locations = Vec::new();
                for p in places {
                    m.push(p);
                    locations.push(self.pop_location(m)?);
                }
                // CommandMoveToMultiLocations (0x00673280, commands.md): type 22, int 4 the count,
                // ints 5 and 6 the first place (lowered to the last when past it, never raised:
                // -1 for none), flag 1 run, flag 15 loop; each place's position alone (vector
                // 5 + i in the exe; here the locations, their facing and area unread). Int 1 also
                // holds the first place, where the host reads it (Paragon's own).
                let run = m.pop_int()? != 0;
                let first = m.pop_int()?;
                let looped = m.pop_int()? != 0;
                let count = locations.len() as i32;
                let first = if first >= count { count - 1 } else { first };
                let mut flags = vec![false; 16];
                (flags[1], flags[15]) = (run, looped);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_POINTS,
                    ints: vec![0, first, 0, 0, count, first, first],
                    locations,
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            566 => {
                let target = m.pop_object()?;
                let forced = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: ATTACK,
                    ints: vec![forced],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            327 => {
                let facing = m.pop_float()?;
                let v = self.keep_command(CommandData {
                    kind: TURN,
                    floats: vec![facing],
                    ..CommandData::default()
                });
                m.push(v);
            }
            582 => {
                let ability = m.pop_int()?;
                let target = m.pop_object()?;
                let point = m.pop_vector()?;
                let conjure = m.pop_float()?;
                let item = m.pop_string()?.to_string();
                let v = self.keep_command(CommandData {
                    kind: USE_ABILITY,
                    ints: vec![ability],
                    // The engine's layout: float 0 the conjure time, vector 0 the point (here the location).
                    floats: vec![conjure],
                    location: Some(Location {
                        position: point,
                        ..Location::default()
                    }),
                    objects: vec![target],
                    strings: vec![item],
                    ..CommandData::default()
                });
                m.push(v);
            }
            586 => {
                let target = m.pop_object()?;
                let action = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: USE_OBJECT,
                    ints: vec![action],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            561 => {
                // CommandMoveAwayFromObject (0x0066F430, commands.md): a MoveToObject (type 21), its
                // range 0.5 and 0, float 4 the distance away, flag 1 run, flag 5 set.
                let target = m.pop_object()?;
                let away = m.pop_float()?;
                let run = m.pop_int()? != 0;
                let mut flags = vec![false; 6];
                (flags[1], flags[5]) = (run, true);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_OBJECT,
                    floats: vec![0.5, 0.0, 0.0, 0.0, away],
                    objects: vec![target],
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            811 => {
                // CommandFly (ScriptCommand::COMMANDFLY 0x0066F5C0, commands.md): the place to fly to, and
                // the one static command; flag 0 is a second int script.ldf does not declare, popped after
                // the location only when the call gives more than one argument (`if (1 < paramCount)`). The
                // shipped scripts give it: rules_core and ai_main_h_2's users push FALSE then the location.
                let l = self.pop_location(m)?;
                let flag = if args > 1 { m.pop_int()? != 0 } else { false };
                let v = self.keep_command(CommandData {
                    kind: FLY,
                    location: Some(l),
                    flags: vec![flag],
                    is_static: true,
                    ..CommandData::default()
                });
                m.push(v);
            }
            162 => {
                let set = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: SWITCH_WEAPON_SETS,
                    ints: vec![set],
                    ..CommandData::default()
                });
                m.push(v);
            }
            158 | 159 => {
                // Sheathing (0x0066FB30, commands.md), int 0 whether it sheathes (0) or draws (1).
                let v = self.keep_command(CommandData {
                    kind: SHEATHING,
                    ints: vec![i32::from(command == 159)],
                    ..CommandData::default()
                });
                m.push(v);
            }
            246 => {
                let target = m.pop_object()?;
                let death = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: DEATHBLOW,
                    ints: vec![death],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            579 => {
                // CommandStartConversation (0x0066E1F0, commands.md): filled only when the script
                // runs for a valid OBJECT_SELF; else a command of no type and no arguments. The
                // exe faults when one is started with an invalid target; here the host fails it.
                let target = m.pop_object()?;
                let dialog = m.pop_string()?.to_string();
                let c = if self.world.get(m.caller).is_some() {
                    CommandData {
                        kind: START_CONVERSATION,
                        objects: vec![target],
                        strings: vec![dialog],
                        ..CommandData::default()
                    }
                } else {
                    CommandData::default()
                };
                let v = self.keep_command(c);
                m.push(v);
            }
            587 => {
                // InteractWithObject (0x0065C110, commands.md): for a creature only, then for the
                // target too if it is a creature (its other party the creature, not the initiator).
                let creature = m.pop_object()?;
                let target = m.pop_object()?;
                let ints = (0..5).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
                let is_creature =
                    |w: &World, o: u32| w.get(o).is_some_and(|o| o.kind == crate::world::ObjectType::Creature);
                if is_creature(self.world, creature) {
                    self.interact(creature, target, true, &ints);
                    if is_creature(self.world, target) {
                        self.interact(target, creature, false, &ints);
                    }
                }
            }
            20 => {
                let object = m.pop_object()?;
                let c = self
                    .world
                    .get(object)
                    .and_then(|o| o.previous.clone())
                    .unwrap_or_default();
                let v = self.keep_command(c);
                m.push(v);
            }
            534 => {
                // RemoveCommandByIndex (0x0065C040, commands.md): the queue alone (index 0 the next
                // waiting), its low 16 bits unsigned; taken out silently, with no end.
                let object = m.pop_object()?;
                let index = queue_index(m.pop_int()?);
                if let Some(o) = self.world.get_mut(object)
                    && index < o.commands.len()
                {
                    o.commands.remove(index);
                }
            }
            540 => {
                // The command under way ends as cleared (COMMAND_FAILED_COMMAND_CLEARED).
                let object = m.pop_object()?;
                let current = self.world.get_mut(object).and_then(|o| o.current.take());
                if let Some(c) = current {
                    self.world.command_ended(object, &c, CLEARED, false);
                }
            }
            562 | 563 => {
                let item = m.pop_object()?;
                let (kind, ints) = if command == 562 {
                    (EQUIP_ITEM, vec![m.pop_int()?, m.pop_int()?])
                } else {
                    (UNEQUIP_ITEM, Vec::new())
                };
                let v = self.keep_command(CommandData {
                    kind,
                    ints,
                    objects: vec![item],
                    ..CommandData::default()
                });
                m.push(v);
            }
            // GetCommandIsPlayerIssued (0x00651090): 0 for a script's command; the host's orders do
            // not mark theirs yet. GetCommandPriority (0x0066EC10): always 0, nothing read.
            628 | 730 => {
                self.pop_command(m)?;
                m.push(Value::Int(0));
            }
            87 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let c = self
                    .world
                    .get(object)
                    .and_then(|o| o.locals.commands.get(&*name))
                    .cloned()
                    .unwrap_or_default();
                let v = self.keep_command(c);
                m.push(v);
            }
            88 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let c = self.pop_command(m)?;
                if let Some(o) = self.world.get_mut(object) {
                    o.locals.commands.insert(name, c);
                }
            }
            123 => {
                let object = m.pop_object()?;
                let enable = m.pop_int()? != 0;
                let kind = m.pop_int()?;
                if let Some(o) = self.world.get_mut(object) {
                    if enable {
                        o.disabled_events.remove(&kind);
                    } else {
                        o.disabled_events.insert(kind);
                    }
                }
            }
            124 | 125 => {
                // RegisterEventListener (0x00658DB0, DAOLib dev/script_commands/events.md) ignores
                // EVENT_TYPE_LISTENER (21) and any type from 105 up (a signed compare: negative
                // types are taken), so the scripts' own events (1000 up) cannot be listened to;
                // the listener is not looked up. UnregisterEventListener (0x00658F20) has no such
                // filter. Who hears what, and when: events::dispatch.
                let target = m.pop_object()?;
                let listener = m.pop_object()?;
                let kind = m.pop_int()?;
                if command == 125 {
                    self.world.unlisten(target, listener, kind);
                } else if kind != crate::events::LISTENER && kind < 105 {
                    self.world.listen(target, listener, kind);
                }
            }
            133 => {
                // HandleEvent_String (0x006588E0, events.md): the event handed to OBJECT_SELF at
                // once with sName as the script, or its own script where sName is empty; not
                // through engineevents.gda. By OBJECT_SELF's kind (Functions::hand_on): an area's or
                // the module's script run alone (0x0067BFB0, 0x005FE840); another object's through
                // Functions::deliver (0x006985F0), where an event type it has switched off or no
                // script runs nothing, and its listeners are told after. A script not in the install
                // runs nothing and the caller goes on (0x00658A77 returns 0; Functions::handle_event).
                // The exe does not cut ".ncs" from sName: nothing in the handler strips an extension, so
                // such a name loads as "x.ncs.ncs" (the loader 0x00A2DC10 appends ".ncs") and Resources::Find
                // (0x004D5BA0), lower-casing it and keying the type on its last three characters, finds the
                // type and no source: nothing runs, silently (events.md and FILES.md, read 2026-10-29 by
                // lib-agent-2). handle_event takes the name as given, so the same.
                let e = self.pop_event(m)?;
                let name = m.pop_string()?;
                let caller = m.caller;
                let name = if name.is_empty() {
                    self.world.get(caller).map(|o| o.script.clone()).unwrap_or_default()
                } else {
                    name.to_string()
                };
                self.hand_on(caller, e, &name)?;
            }
            // The running script: its name, and as a resource with its extension.
            145 => m.push(Value::String(m.script.clone().into())),
            308 => m.push(Value::Resource(format!("{}.ncs", m.script).into())),
            // Events' locations and resources.
            131 | 735 => {
                let e = self.pop_event(m)?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                if command == 131 {
                    // GetEventLocation (0x00658470, events.md): the event keeps a position alone
                    // (its vector), (0, 0, 0) past the end; the area is its creator's where the
                    // creator is now, 0 (not OBJECT_INVALID) for a creator that is not there; the
                    // orientation (0, 0, 0), a facing of 0 here (a location keeps a facing, not a
                    // vector: the exe's empty orientation reads back as -90 through
                    // GetFacingFromLocation, not represented).
                    let area = self.world.get(e.creator).map_or(0, |o| o.area);
                    let position = e.locations.get(i).map_or([0.0; 3], |l| l.position);
                    let v = self.keep_location(Location {
                        area,
                        position,
                        facing: 0.0,
                        orientation: None,
                    });
                    m.push(v);
                } else {
                    // GetEventResource (0x00659090): a name that is not a resource's name (1 to 32
                    // characters of letters, digits, `_-() .`, with an extension of up to 3 after
                    // a `.` not first) reads back empty.
                    let r = e.resources.get(i).filter(|r| resource_name(r)).cloned();
                    m.push(Value::Resource(r.unwrap_or_default().into()));
                }
            }
            132 | 734 => {
                // SetEventLocation (0x006585F0) keeps the location's position alone, its area and
                // orientation dropped; SetEventResource (0x006591D0) the name as given, unchecked.
                // A negative index: SetEventLocation faults in the exe (CDataArrays::SetVector 0x00A5A9B0
                // resizes by index + 1 and stores at data + index x 16 with no bounds check, events.md, [C] by the
                // arithmetic); Paragon keeps "nothing changes".
                let mut e = self.pop_event(m)?;
                let i = usize::try_from(m.pop_int()?).ok();
                if command == 132 {
                    let l = self.pop_location(m)?;
                    let kept = Location {
                        area: OBJECT_INVALID,
                        position: l.position,
                        facing: 0.0,
                        orientation: None,
                    };
                    if let Some(i) = i {
                        put(
                            &mut e.locations,
                            i,
                            Location {
                                area: OBJECT_INVALID,
                                ..Location::default()
                            },
                            kept,
                        );
                    }
                } else {
                    let r = m.pop_string()?.to_string();
                    if let Some(i) = i {
                        put(&mut e.resources, i, String::new(), r);
                    }
                }
                let v = self.event_value(e);
                m.push(v);
            }
            122 => {
                // SetEventScript (0x00658AA0, events.md): the name cut at its first `.`
                // (R"x.ncs" is x); empty clears the script, so its events then run nothing. Not
                // checked to exist; events already queued run the new one.
                let object = m.pop_object()?;
                let script = m.pop_string()?;
                let stem = script.split('.').next().unwrap_or_default().to_owned();
                if let Some(o) = self.world.get_mut(object) {
                    o.script = stem;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }

    /// `CCCreature::ForScript_InteractWithObject` (0x006A9390, commands.md): a creature already
    /// interacting (its current command type 37) takes the new id, pose, loops and exit with no
    /// new command; else an interaction is queued at its front: object 0 the other party, ints 0
    /// to 2 the id, pose and loops, flag 2 whether it began it, flag 4 bPlayExit, flag 1
    /// bSkipReposition. `ints` are the script's id, pose, loops, bPlayExit, bSkipReposition.
    fn interact(&mut self, creature: u32, other: u32, initiator: bool, ints: &[i32]) {
        let mut flags = vec![false; 5];
        (flags[1], flags[2], flags[4]) = (ints[4] != 0, initiator, ints[3] != 0);
        let id = self.world.next_command_id();
        let Some(o) = self.world.get_mut(creature) else { return };
        if let Some(c) = o.current.as_mut().filter(|c| c.kind == INTERACT) {
            c.ints = ints[..3].to_vec();
            if c.flags.len() < 5 {
                c.flags.resize(5, false);
            }
            c.flags[4] = ints[3] != 0;
            return;
        }
        o.commands.push_front(CommandData {
            id,
            kind: INTERACT,
            ints: ints[..3].to_vec(),
            objects: vec![other],
            flags,
            ..CommandData::default()
        });
    }

    /// `ClearAllCommands(hard, 0)` (0x0073C930; DAOLib dev/TURN_BASED.md, "A soft
    /// ClearAllCommands mid-swing"): the queued commands not static freed, with no
    /// COMMAND_COMPLETE; the command under way cleared (`ClearCurrentCommand(-2, 0, hard, 0)`,
    /// 0x0073C730: COMMAND_COMPLETE with COMMAND_FAILED_COMMAND_CLEARED) unless static, and, a
    /// soft clear, only where its running step is interruptible (`interruptible`) or there is none, a finished command's
    /// list being empty (ClearCurrentCommand(result, immediate, a3, a4): cleared where the list is empty, or a3 is 1, or a3
    /// is 0 and the first sub-action's +4 is 0; ClearAllCommands(x, y) passes (-2, 0, x, y); DAOLib 7713a03 commands.md).
    /// Whether there was anything to clear.
    fn clear(&mut self, object: u32, hard: bool) -> bool {
        let Some(o) = self.world.get_mut(object) else {
            return false;
        };
        let queued = o.commands.len();
        o.commands.retain(|c| c.is_static);
        let cleared = o.current.as_ref().is_some_and(|c| {
            !c.is_static && (hard || o.finished.is_some_and(|(id, _)| id == c.id) || interruptible(c))
        });
        let current = if cleared { o.current.take() } else { None };
        let had = o.commands.len() < queued || current.is_some();
        if let Some(c) = current {
            self.world.command_ended(object, &c, CLEARED, false);
        }
        had
    }

    /// The add behaviour of a command of `kind` given to an object (QueueCommand, 0x0073CD10):
    /// AddCommand's nOverrideAddBehavior where it is 0 or more (WR_AddCommand passes -1, its
    /// default, so the table's); else commands.gda's (table 94) row of the kind, its
    /// `AddBehaviorSelf` where the command under way is of the same kind, else `AddBehavior`;
    /// with no tables, 0, nothing cleared (a stand-in).
    fn add_behaviour(&self, object: u32, kind: i32, overridden: i32) -> i32 {
        if overridden >= 0 {
            return overridden;
        }
        let same = self
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.kind == kind);
        let column = if same { "AddBehaviorSelf" } else { "AddBehavior" };
        self.data
            .and_then(|d| d.m2da_int(TABLE_COMMANDS, column, kind, ""))
            .unwrap_or(ADD_APPEND)
    }
}

/// A command queued at the front with an add behaviour given, as the engine's own `QueueNewCommand` does it (`0x0073D000`, then
/// `QueueCommand` `0x0073CD10`): the behaviour's clear first, by the same `ClearAllCommands` the scripts' commands go through
/// (`Functions::clear`: soft 1, hard 2; static commands stay), then the command in front. The evade's (`0x0073D150`: front, not
/// static, override 2) is one. False where there is no such object.
pub fn queue_command_front(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    queue_new_command(world, object, command, behaviour, true)
}

/// A command queued at the back with an add behaviour given, as `QueueNewCommand` (`0x0073D000`) with front 0 does it: the
/// behaviour's clear first, then the command at the back. The party follow's new move (0x007610B3-0x007610D0) and a click's
/// (0x006ADF70) are such: front 0, static 0, override -1, so commands.gda's row 20 (Move To Point: AddBehavior and
/// AddBehaviorSelf both 2), a hard clear. A player's command (`FLAG_PLAYER`) raises PLAYER_COMMAND_ADDED as `add_command`
/// does. False where there is no such object.
pub fn queue_command_back(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    queue_new_command(world, object, command, behaviour, false)
}

/// The player's order of `kind`, as `CCObject::QueuePlayerCommand` (0x0073D060) queues it: `QueueNewCommand(type, params,
/// front 0, static 0, player issued 1, override -1)` (0x0073D000) marks it the player's (+0x10, `FLAG_PLAYER` here) and
/// hands it to `QueueCommand` (0x0073CD10) with the override -1, so commands.gda's add behaviour of its type is applied
/// before it goes at the back of the queue: `AddBehaviorSelf` when the current command is of the same type, else
/// `AddBehavior` (0x0073CDD8-0x0073CDEA). An ability order (`Orders::UseAbility` 0x007F6690) so hard-clears what the
/// creature was doing, the Wait the party's AI gives an idle controlled creature among it (`AI_SetPartyAllowedToAttack`,
/// ai_main_h_2.nss:3357-3378), and behind an ability under way soft-clears the queue and waits for it (DAOLib 09f508f
/// dev/PARTY.md, "The order clears what the creature is doing"). PLAYER_COMMAND_ADDED (94) is raised ahead of the clear.
/// False where there is no such object.
pub fn queue_player_command(world: &mut World, object: u32, mut command: CommandData) -> bool {
    command.set_flag(FLAG_PLAYER, true);
    let same = world
        .get(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.kind == command.kind);
    let behaviour = match (command.kind, same) {
        (USE_ABILITY, false) => USE_ABILITY_ADD_BEHAVIOUR,
        (USE_ABILITY, true) => USE_ABILITY_ADD_BEHAVIOUR_SELF,
        // Another type's row is not carried here (`World` holds no tables): its add behaviour from the tables a script
        // reads, which the host's orders do not have, so appended.
        _ => -1,
    };
    queue_new_command(world, object, command, behaviour, false)
}

/// commands.gda's (table 94) row 25, Use Ability: AddBehavior 2, a hard clear, and AddBehaviorSelf 1, a soft one (DAOLib
/// dev/PARTY.md, dev/gda_schema.csv). The exe passes override -1, so the table's; here the table's values, as `World`
/// carries no tables (the follow's row 20 is kept so, follow.rs).
const USE_ABILITY_ADD_BEHAVIOUR: i32 = 2;
const USE_ABILITY_ADD_BEHAVIOUR_SELF: i32 = 1;

fn queue_new_command(world: &mut World, object: u32, mut command: CommandData, behaviour: i32, front: bool) -> bool {
    if world.get(object).is_none() {
        return false;
    }
    command.id = world.next_command_id();
    if command.flag(FLAG_PLAYER) {
        // QueueCommand raises EVENT_TYPE_PLAYER_COMMAND_ADDED before the add behaviour (`add_command`).
        world.player_command_added(object, command.kind);
    }
    let mut f = Functions::new(world);
    match f.add_behaviour(object, command.kind, behaviour) {
        ADD_SOFT_CLEAR => _ = f.clear(object, false),
        ADD_HARD_CLEAR => _ = f.clear(object, true),
        _ => {}
    }
    match world.get_mut(object) {
        Some(o) => {
            let ability = (command.kind == USE_ABILITY && o.kind == crate::world::ObjectType::Creature)
                .then(|| command.ints.first().copied().unwrap_or(0));
            if front {
                o.commands.push_front(command);
            } else {
                o.commands.push_back(command);
            }
            if let Some(ability) = ability {
                world.queued_abilities.push((object, ability));
            }
            true
        }
        None => false,
    }
}

/// The arguments a command function may be given beyond script.ldf's count, popped by its exe handler only when
/// the call's count says so: CommandFly's int (0x0066F5C0 pops it `if (1 < paramCount)`), which the shipped
/// scripts were compiled with (rules_core, ai_main_h_2's creature scripts: 82 calls; script census).
pub(crate) fn undeclared_arguments(command: u16) -> u8 {
    match command {
        811 => 1,
        _ => 0,
    }
}

/// The arguments the command and location functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        17 => 2,                          // GetFacing (oTarget, bMirrorYAxis)
        18 => 3,                          // SetFacing (oTarget, fFacing, bMirrorYAxis)
        21 => 1,                          // GetPosition
        41 => 3,                          // Vector
        454 => 3,                         // Location (oArea, vPosition, fAngle)
        455 | 457 | 459 | 461 | 463 => 1, // IsLocationValid, GetLocation, GetPosition/Area/FacingFromLocation
        458 => 2,                         // SetLocation
        533 => 5,                         // AddCommand
        535 | 538 | 536 | 716 => 2,       // RemoveCommand, ClearAllCommands, GetCommandByIndex, SetCommandResult
        724 | 539 | 541 => 1,             // GetCommandQueueSize, GetCurrentCommand, GetCommandType
        544 | 546 | 550 => 2,             // GetCommandInt, Float, Object
        569 => 4,                         // CommandPlayAnimation
        578 => 1,                         // CommandWait
        559 => 3,                         // CommandMoveToLocation
        581 => 1,                         // CommandJumpToLocation
        560 => 5,                         // CommandMoveToObject
        580 => 1,                         // CommandJumpToObject
        545 | 547 | 551 => 3,             // SetCommandInt, Float, Object
        644 => 4,                         // CommandMoveToMultiLocations
        566 | 586 | 246 | 579 => 2,       // CommandAttack, UseObject, DeathBlow, StartConversation
        327 | 811 | 162 | 20 => 1,        // CommandTurn, Fly, SwitchWeaponSet, GetPreviousCommand
        582 => 5,                         // CommandUseAbility
        561 => 3,                         // CommandMoveAwayFromObject
        158 | 159 | 145 | 308 => 0,       // Sheathe, Unsheathe, GetCurrentScriptName, Resource
        587 => 7,                         // InteractWithObject
        131 | 735 => 2,                   // GetEventLocation, GetEventResource
        132 | 734 => 3,                   // SetEventLocation, SetEventResource
        122 => 2,                         // SetEventScript
        534 | 87 => 2,
        540 | 563 | 628 | 730 => 1,
        562 | 88 => 3,
        123..=125 => 3,
        133 => 2,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::tests::call;
    use crate::world::ObjectType;
    use Value::{Float as F, Int as I, Object as O};

    fn creature(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        w.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
    }

    /// The COMMAND_COMPLETE events queued, each as its type and status.
    fn completions(w: &mut World) -> Vec<(i32, i32)> {
        std::iter::from_fn(|| w.next_due())
            .filter(|q| q.event.kind == COMMAND_COMPLETE)
            .map(|q| (q.event.ints[0], q.event.ints[1]))
            .collect()
    }

    fn command(w: &World, v: &Value) -> CommandData {
        match v {
            Value::Engine(Engine { kind: COMMAND, id }) => match w.engine(*id) {
                Some(EngineData::Command(c)) => c.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    /// AddCommand(o, c): at the back, not static, nothing cleared.
    fn add(w: &mut World, o: u32, c: &Value) {
        call(w, o, 533, &[O(o), c.clone(), I(0), I(0), I(0)]);
    }

    /// A player's order queued raises EVENT_TYPE_PLAYER_COMMAND_ADDED (94) to the ordered creature, int 0 the command's
    /// type (0x0073CD10; DAOLib dev/PARTY.md under ON_ORDER_RECEIVED); a script's command does not.
    #[test]
    fn a_players_order_raises_player_command_added() {
        let mut w = World::default();
        let c = creature(&mut w);
        let _ = w.take_due_for_test();
        w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            },
        );
        assert!(w.take_due_for_test().is_empty());
        let mut order = CommandData {
            kind: ATTACK,
            ..CommandData::default()
        };
        order.set_flag(FLAG_PLAYER, true);
        w.add_command(c, order);
        let raised = w.take_due_for_test();
        assert_eq!(raised.len(), 1);
        let (to, e) = &raised[0];
        assert_eq!(
            (*to, e.kind, e.target, e.ints.as_slice()),
            (c, PLAYER_COMMAND_ADDED, c, &[ATTACK][..])
        );
    }

    /// A command whose last sub-action answered 1 stays current and ends with success at the object's next step, not in
    /// the step that finished it (RunCurrentCommand 0x0073CB60 never ends it; StepCommands 0x0073D320's head does).
    #[test]
    fn a_finished_command_ends_at_the_next_step() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        let next = call(&mut w, c, 578, &[F(2.0)]).remove(0);
        add(&mut w, c, &wait);
        add(&mut w, c, &next);
        assert_eq!(w.start_next(c).map(|c| c.kind), Some(WAIT));
        w.complete(c, SUCCESSFUL);
        // Still current, and nothing begins behind it in this step.
        assert!(w.finished(c) && w.under_way(c).is_none());
        assert!(w.start_next(c).is_none());
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert!(completions(&mut w).is_empty());
        // The same step's head ends nothing.
        crate::events::end_finished_commands(&mut w, None, None);
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
        assert_eq!(w.start_next(c).map(|c| c.floats.clone()), Some(vec![2.0]));
    }

    /// COMMAND_COMPLETE names the owner as object 0 and the command's own object 0 as object 1, -1 for a command without
    /// objects (`Commands::SendCommandComplete` 0x00743DD0). Object 1 is the last target `rules_core` hands the AI after
    /// an attack, from which the controlled creature's partial AI attacks again (#294).
    #[test]
    fn command_complete_names_the_owner_and_the_target() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let t = w.add(ObjectType::Creature, "t", "t", area, [1.0, 0.0, 0.0]);
        w.add_command(
            c,
            CommandData {
                kind: ATTACK,
                ints: vec![0],
                objects: vec![t],
                ..CommandData::default()
            },
        );
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
        let _ = w.take_due_for_test();
        let mut objects = Vec::new();
        for _ in 0..2 {
            assert!(w.start_next(c).is_some());
            w.complete(c, SUCCESSFUL);
            w.advance_step();
            objects.extend(
                std::iter::from_fn(|| w.next_due())
                    .filter(|q| q.event.kind == COMMAND_COMPLETE)
                    .map(|q| (q.event.ints[0], q.event.objects.clone())),
            );
        }
        assert_eq!(
            objects,
            [
                (ATTACK, vec![c, t, OBJECT_INVALID]),
                (WAIT, vec![c, OBJECT_INVALID, OBJECT_INVALID])
            ]
        );
    }

    /// A clear between the finishing step and the next ends the finished command as cleared (-2), not with success; a
    /// soft one too, the command having no sub-action left (ClearCurrentCommand 0x0073C730: the list's first element null).
    #[test]
    fn a_clear_before_the_next_step_wins() {
        for hard in [1, 0] {
            let mut w = World::default();
            let c = creature(&mut w);
            // A PlayAnimation's step does not give way to a soft clear while it runs (`interruptible`).
            let play = call(&mut w, c, 569, &[I(640), I(1), I(0), I(1)]).remove(0);
            add(&mut w, c, &play);
            w.start_next(c);
            w.complete(c, SUCCESSFUL);
            call(&mut w, c, 538, &[O(c), I(hard)]);
            w.advance_step();
            let ended = completions(&mut w);
            assert_eq!(ended.len(), 1, "{hard}");
            assert_eq!(ended[0].1, CLEARED, "{hard}");
            assert!(w.get(c).unwrap().current.is_none());
        }
    }

    /// An inactive object, or one whose update is held (a conversation's frozen), takes no step: its finished command
    /// stays current until its update runs again (StepCommands' head tests +0x2C5; CCCreature::Update returns early).
    #[test]
    fn a_finished_command_waits_out_a_held_update() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
        w.start_next(c);
        w.complete(c, SUCCESSFUL);
        w.frozen.insert(c);
        w.advance_step();
        assert!(w.finished(c) && completions(&mut w).is_empty());
        w.frozen.clear();
        w.get_mut(c).unwrap().active = false;
        w.advance_step();
        assert!(w.finished(c));
        w.get_mut(c).unwrap().active = true;
        w.advance_step();
        assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
    }

    /// Every object kind's update steps its commands (slot 87: CCPlaceable 0x0074DA40, CCItem 0x00752B40, CCTrigger
    /// 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0 call StepCommands as CCCreature::Update does): a placeable's or a
    /// trigger's finished command ends at its next step too.
    #[test]
    fn other_objects_end_their_finished_commands_at_the_next_step() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        for kind in [ObjectType::Placeable, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, [0.0; 3]);
            let wait = CommandData {
                kind: WAIT,
                floats: vec![1.0],
                ..CommandData::default()
            };
            w.add_command(o, wait);
            assert_eq!(w.start_next(o).map(|c| c.kind), Some(WAIT));
            w.complete(o, SUCCESSFUL);
            assert!(w.finished(o) && completions(&mut w).is_empty());
            w.advance_step();
            assert!(w.get(o).unwrap().current.is_none());
            assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
        }
    }

    /// A failure ends the command in the step that ran it (0x0073D3C3-0x0073D436).
    #[test]
    fn a_failure_ends_at_once() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
        w.start_next(c);
        w.complete(c, -4);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w), [(WAIT, -4)]);
    }

    /// A command saved with no sub-action left is ended by the first step after the load, with success.
    #[test]
    fn a_restored_command_with_no_sub_action_ends_at_the_first_step() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        };
        w.restore_commands(c, Some(wait), Vec::new(), Some(Vec::new()));
        assert!(w.finished(c) && w.get(c).unwrap().resumed.is_none());
        w.advance_step();
        assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
    }

    #[test]
    fn equip_and_unequip_do_nothing_and_succeed() {
        // commands.md: their start adds no sub-action, so they complete with success on the next step, each its own.
        let mut w = World::default();
        let c = creature(&mut w);
        let item = w.add(ObjectType::Item, "i", "i", w.module(), [0.0; 3]);
        let equip = call(&mut w, c, 562, &[O(item), I(0), I(-1)]).remove(0);
        assert_eq!(command(&w, &equip).ints, [0, -1]);
        let unequip = call(&mut w, c, 563, &[O(item)]).remove(0);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        for v in [&equip, &unequip, &wait] {
            add(&mut w, c, v);
        }
        assert!(w.start_next(c).is_none());
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(EQUIP_ITEM));
        w.advance_step();
        assert!(w.start_next(c).is_none());
        w.advance_step();
        assert_eq!(w.start_next(c).map(|c| c.kind), Some(WAIT));
        assert_eq!(completions(&mut w), [(EQUIP_ITEM, 1), (UNEQUIP_ITEM, 1)]);
        let previous = call(&mut w, c, 20, &[O(c)]).remove(0);
        assert_eq!(command(&w, &previous).kind, UNEQUIP_ITEM);
    }

    #[test]
    fn removed_by_its_number_the_current_cleared_unless_static() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
        w.start_next(c);
        // The current command, by a copy of it (GetCurrentCommand keeps its number).
        let current = call(&mut w, c, 539, &[O(c)]).remove(0);
        call(&mut w, c, 535, &[O(c), current]);
        assert!(w.idle(c));
        assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
        // GetPreviousCommand: the cleared one.
        let previous = call(&mut w, c, 20, &[O(c)]).remove(0);
        assert_eq!(command(&w, &previous).kind, WAIT);
        // A fly is made static, but AddCommand overwrites that with its bStatic: queued with
        // FALSE it is cleared while under way, with TRUE it is not.
        let here = call(&mut w, c, 457, &[O(c)]).remove(0);
        let fly = call(&mut w, c, 811, std::slice::from_ref(&here)).remove(0);
        assert!(command(&w, &fly).is_static);
        // As the shipped scripts call it, with the second int script.ldf does not declare (pushed before the
        // location, so popped after it): taken through the count check, as flag 0.
        let flown = call(&mut w, c, 811, &[here, I(1)]).remove(0);
        assert_eq!(command(&w, &flown).flags, [true]);
        add(&mut w, c, &fly);
        w.start_next(c);
        call(&mut w, c, 535, &[O(c), fly.clone()]);
        assert!(w.idle(c));
        assert_eq!(completions(&mut w), [(FLY, CLEARED)]);
        call(&mut w, c, 533, &[O(c), fly.clone(), I(0), I(1), I(0)]);
        w.start_next(c);
        call(&mut w, c, 535, &[O(c), fly]);
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(FLY));
        // A null command removes nothing (the exe faults).
        call(&mut w, c, 535, &[O(c), Value::Engine(Engine { kind: COMMAND, id: 0 })]);
        assert!(completions(&mut w).is_empty());
    }

    #[test]
    fn queue_indices_are_their_low_16_bits() {
        let mut w = World::default();
        let c = creature(&mut w);
        for seconds in [1.0, 2.0] {
            let wait = call(&mut w, c, 578, &[F(seconds)]).remove(0);
            add(&mut w, c, &wait);
        }
        // -1 is 65535: past the end, a null command (not the current one); 65536 is 0.
        let none = call(&mut w, c, 536, &[O(c), I(-1)]).remove(0);
        assert_eq!(command(&w, &none).kind, 0);
        let first = call(&mut w, c, 536, &[O(c), I(65536)]).remove(0);
        assert_eq!(command(&w, &first).floats, [1.0]);
        call(&mut w, c, 534, &[O(c), I(-1)]);
        assert_eq!(w.get(c).unwrap().commands.len(), 2);
        call(&mut w, c, 534, &[O(c), I(65536)]);
        assert_eq!(w.get(c).unwrap().commands[0].floats, [2.0]);
    }

    #[test]
    fn set_command_int_changes_nothing_set_command_float_returns_it() {
        let mut w = World::default();
        let c = creature(&mut w);
        let anim = call(&mut w, c, 569, &[I(640), I(1), I(0), I(1)]).remove(0);
        assert!(call(&mut w, c, 545, &[anim.clone(), I(7), I(0)]).is_empty());
        assert_eq!(command(&w, &anim).ints[0], 640);
        // A negative index is no failure.
        call(&mut w, c, 545, &[anim, I(7), I(-1)]);
        let wait = call(&mut w, c, 578, &[F(1.0)]).remove(0);
        let set = call(&mut w, c, 547, &[wait.clone(), F(5.0), I(2)]).remove(0);
        assert_eq!(command(&w, &set).floats, [1.0, 0.0, 5.0]);
        // The copy keeps the command's number.
        assert_eq!(command(&w, &set).id, command(&w, &wait).id);
        let cleared = call(&mut w, c, 547, &[wait, F(5.0), I(-1)]).remove(0);
        assert!(command(&w, &cleared).floats.is_empty());
    }

    #[test]
    fn constructors_as_the_exe_fills_them() {
        let mut w = World::default();
        let c = creature(&mut w);
        let t = w.add(ObjectType::Creature, "t", "t", w.module(), [0.0; 3]);
        // Sheathe 0, unsheathe 1.
        let sheathe = call(&mut w, c, 158, &[]).remove(0);
        let draw = call(&mut w, c, 159, &[]).remove(0);
        assert_eq!((command(&w, &sheathe).ints[0], command(&w, &draw).ints[0]), (0, 1));
        // MoveToObject(t, bRun, fMinRange 3, bUseOriginalPosition, fMaxRange 1): float 0 the larger.
        let mv = call(&mut w, c, 560, &[O(t), I(1), F(3.0), I(0), F(1.0)]).remove(0);
        let mv = command(&w, &mv);
        assert_eq!(
            (mv.floats.as_slice(), mv.flags[1], mv.flags[5]),
            (&[3.0, 3.0][..], true, false)
        );
        // MoveToMultiLocations: the first place lowered to the last.
        let here = call(&mut w, c, 457, &[O(c)]).remove(0);
        let places = Value::Array(0x41, vec![here.clone(), here]);
        let multi = call(&mut w, c, 644, &[places, I(1), I(5), I(1)]).remove(0);
        let multi = command(&w, &multi);
        assert_eq!(multi.ints[4..], [2, 1, 1]);
        assert!(multi.flags[1] && multi.flags[15]);
        // StartConversation for no valid OBJECT_SELF: a command of no type.
        let talk = call(&mut w, 0xdead, 579, &[O(t), Value::Resource("d".into())]).remove(0);
        assert_eq!(command(&w, &talk).kind, 0);
        let talk = call(&mut w, c, 579, &[O(t), Value::Resource("d".into())]).remove(0);
        assert_eq!(command(&w, &talk).kind, START_CONVERSATION);
    }

    #[test]
    fn interaction_on_both_creatures_or_none() {
        let mut w = World::default();
        let c = creature(&mut w);
        let t = w.add(ObjectType::Creature, "t", "t", w.module(), [0.0; 3]);
        let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        let args = |a: u32, b: u32| [O(a), O(b), I(3), I(1), I(-1), I(1), I(0)];
        call(&mut w, c, 587, &args(c, t));
        let mine = w.get(c).unwrap().commands[0].clone();
        let theirs = w.get(t).unwrap().commands[0].clone();
        assert_eq!(mine.ints, [3, 1, -1]);
        assert_eq!((mine.objects[0], mine.flags[2], mine.flags[4]), (t, true, true));
        assert_eq!((theirs.objects[0], theirs.flags[2]), (c, false));
        // A placeable starts nothing, even with a creature as its target.
        call(&mut w, c, 587, &args(chair, t));
        assert_eq!(w.get(t).unwrap().commands.len(), 1);
        // One interacting already takes the new values with no new command.
        w.start_next(c);
        call(&mut w, c, 587, &[O(c), O(chair), I(9), I(2), I(4), I(0), I(0)]);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 0);
        assert_eq!(o.current.as_ref().unwrap().ints, [9, 2, 4]);
    }

    fn location(w: &World, v: &Value) -> Location {
        match v {
            Value::Engine(Engine { kind: LOCATION, id }) => match w.engine(*id) {
                Some(EngineData::Location(l)) => *l,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    fn event(w: &World, v: &Value) -> EventData {
        match v {
            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                Some(EngineData::Event(e)) => e.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    /// The locations' handlers (DAOLib dev/script_commands/locations.md).
    #[test]
    fn locations_as_the_exe_reads_them() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let keep = |w: &mut World, l: Location| Functions::new(w).keep_location(l);
        let at = |area: u32, facing: f32| Location {
            area,
            position: [1.0, 2.0, 0.0],
            facing,
            orientation: None,
        };
        // Valid only in an area: a creature's id is not one.
        let good = keep(&mut w, at(area, 0.0));
        let bad = keep(&mut w, at(c, 0.0));
        assert_eq!(call(&mut w, c, 455, &[good]), [I(1)]);
        assert_eq!(call(&mut w, c, 455, &[bad]), [I(0)]);
        // A facing reads back from -180 to 180.
        let turned = keep(&mut w, at(area, 270.0));
        assert_eq!(call(&mut w, c, 463, &[turned]), [F(-90.0)]);
        // SetLocation to a location whose area is not an area: placed, in the area it is in.
        let other = w.add(ObjectType::Creature, "o", "o", area, [5.0, 5.0, 0.0]);
        let moved = keep(
            &mut w,
            Location {
                facing: 90.0,
                ..at(c, 0.0)
            },
        );
        call(&mut w, c, 458, &[O(other), moved]);
        let o = w.get(other).unwrap();
        assert_eq!((o.area, o.position, o.facing), (area, [1.0, 2.0, 0.0], 90.0));
    }

    /// The orientation as a vector (locations.md): a default location's is empty (invalid at the origin, a facing of -90), a
    /// set one is normalized with its z kept, SetLocationFacing drops the z.
    #[test]
    fn a_locations_orientation_is_a_vector() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let empty = Functions::new(&mut w).keep_location(Location::empty());
        assert_eq!(
            call(&mut w, c, 464, std::slice::from_ref(&empty)),
            [F(0.0), F(0.0), F(0.0)]
        );
        assert_eq!(call(&mut w, c, 463, std::slice::from_ref(&empty)), [F(-90.0)]);
        // At the origin in a real area, the empty orientation makes it invalid; any orientation makes it valid.
        let set = call(&mut w, c, 462, &[empty, O(area)]);
        assert_eq!(call(&mut w, c, 455, &[set[0].clone()]), [I(0)]);
        let ops = vec![
            crate::machine::Op::Const(F(0.0)),
            crate::machine::Op::Const(F(3.0)),
            crate::machine::Op::Const(F(4.0)),
            crate::machine::Op::Const(set[0].clone()),
            crate::machine::Op::Action { command: 465, args: 2 },
            crate::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::machine::Script::assemble("test", ops));
        let mut machine = crate::machine::Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        let up = machine.stack().to_vec();
        assert_eq!(call(&mut w, c, 464, &[up[0].clone()]), [F(0.0), F(0.6), F(0.8)]);
        assert_eq!(call(&mut w, c, 455, &[up[0].clone()]), [I(1)]);
        let flat = call(&mut w, c, 658, &[up[0].clone(), F(0.0)]);
        let v = call(&mut w, c, 464, &[flat[0].clone()]);
        // Script facing 0 is (-sin 0, -cos 0, 0): south, with no z.
        assert!(matches!(v[..], [F(x), F(y), F(z)] if x.abs() < 1e-5 && (y + 1.0).abs() < 1e-5 && z == 0.0));
    }

    /// GetFacing and SetFacing (posorient.md): the script facing is 180 minus the engine angle the object keeps, only
    /// for bMirrorYAxis exactly 1; Location and GetFacingFromLocation map the same way.
    #[test]
    fn script_facing_is_180_minus_the_engine_angle() {
        let mut w = World::default();
        let c = creature(&mut w);
        // SetFacing(c, 0.0): south, the engine angle 180 (orientation (0, -1)).
        call(&mut w, c, 18, &[O(c), F(0.0), I(1)]);
        assert_eq!(w.get(c).unwrap().facing, 180.0);
        assert_eq!(call(&mut w, c, 17, &[O(c), I(1)]), [F(0.0)]);
        // A round trip, and GetFacing's range.
        for a in [-170.0_f32, -90.0, 30.0, 90.0, 179.0] {
            call(&mut w, c, 18, &[O(c), F(a), I(1)]);
            let back = call(&mut w, c, 17, &[O(c), I(1)]);
            assert!(
                matches!(back[..], [Value::Float(b)] if (b - a).abs() < 1e-3),
                "{a}: {back:?}"
            );
        }
        // West (90) is the engine angle 90; east (270, read as -90) is -90.
        call(&mut w, c, 18, &[O(c), F(270.0), I(1)]);
        assert_eq!(w.get(c).unwrap().facing, -90.0);
        // bMirrorYAxis 0, 2 and -1 are the engine angle both ways: only exactly 1 mirrors.
        for mirror in [0, 2, -1] {
            call(&mut w, c, 18, &[O(c), F(30.0), I(mirror)]);
            assert_eq!(w.get(c).unwrap().facing, 30.0, "mirror {mirror}");
            assert_eq!(call(&mut w, c, 17, &[O(c), I(mirror)]), [F(30.0)]);
        }
        assert_eq!(call(&mut w, c, 17, &[O(c), I(1)]), [F(150.0)]);
        // An id not found gives -1.0.
        assert_eq!(call(&mut w, c, 17, &[O(9999), I(1)]), [F(-1.0)]);
        // GetFacingFromLocation reads the script facing back from the engine angle a location keeps.
        let area = w.get(c).unwrap().area;
        let l = Functions::new(&mut w).keep_location(Location {
            area,
            position: [1.0, 2.0, 0.0],
            facing: 180.0,
            orientation: None,
        });
        assert_eq!(call(&mut w, c, 463, &[l]), [F(0.0)]);
    }

    /// GetEventLocation and SetEventLocation keep a position alone, the area the creator's;
    /// GetEventResource answers a name that is a resource's alone; SetEventScript cuts at the first
    /// `.` (events.md).
    #[test]
    fn events_locations_resources_and_scripts() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
        let l = Functions::new(&mut w).keep_location(Location {
            area: elsewhere,
            position: [3.0, 4.0, 5.0],
            facing: 45.0,
            orientation: None,
        });
        let mut e = EventData::new(1001);
        e.creator = c;
        let ev = Functions::new(&mut w).event_value(e);
        let ev = call(&mut w, c, 132, &[ev, I(0), l]).remove(0);
        let got = call(&mut w, c, 131, &[ev.clone(), I(0)]).remove(0);
        let got = location(&w, &got);
        assert_eq!((got.area, got.position, got.facing), (area, [3.0, 4.0, 5.0], 0.0));
        // With a creator that is not there, area 0.
        let mut orphan = event(&w, &ev);
        orphan.creator = OBJECT_INVALID;
        let orphan = Functions::new(&mut w).event_value(orphan);
        let got = call(&mut w, c, 131, &[orphan, I(0)]).remove(0);
        assert_eq!(location(&w, &got).area, 0);
        // Resources: stored as given, read back checked.
        let mut ev = ev;
        for (i, name) in ["rules_core.ncs", "rules_core", "a.b.c.ncsx", "x.utc"]
            .iter()
            .enumerate()
        {
            ev = call(&mut w, c, 734, &[ev, I(i as i32), Value::Resource((*name).into())]).remove(0);
        }
        let read = |w: &mut World, ev: &Value, i: i32| call(w, c, 735, &[ev.clone(), I(i)]);
        assert_eq!(read(&mut w, &ev, 0), [Value::Resource("rules_core.ncs".into())]);
        assert_eq!(read(&mut w, &ev, 1), [Value::Resource("".into())]);
        assert_eq!(read(&mut w, &ev, 2), [Value::Resource("".into())]);
        assert_eq!(read(&mut w, &ev, 3), [Value::Resource("x.utc".into())]);
        assert_eq!(event(&w, &ev).resources[1], "rules_core");
        // SetEventScript.
        call(&mut w, c, 122, &[O(c), Value::Resource("creature_core.ncs".into())]);
        assert_eq!(w.get(c).unwrap().script, "creature_core");
        call(&mut w, c, 122, &[O(c), Value::Resource("a.b".into())]);
        assert_eq!(w.get(c).unwrap().script, "a");
    }

    /// commands.gda's AddBehavior and AddBehaviorSelf as the game has them (table 94, the rows
    /// used here: Wait 1/1, Play Animation 1/1, Jump To Point 2/2, Use Ability 2/1), and the
    /// animation tables' rows a PlayAnimation reads: Lily's 650 "Crouch Pray Enter" (one-shot,
    /// TransitionTo 652), 652 its loop (Type 1, its exit 654), 654; 640 a one-shot with no
    /// TransitionTo, 660 a loop with none; 999 none.
    struct Tables;

    impl crate::game::Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_COMMANDS, "AddBehavior" | "AddBehaviorSelf", WAIT | PLAY_ANIMATION) => Some(1),
                (TABLE_COMMANDS, "AddBehavior" | "AddBehaviorSelf", JUMP_TO_LOCATION) => Some(2),
                (TABLE_COMMANDS, "AddBehavior", USE_ABILITY) => Some(2),
                (TABLE_COMMANDS, "AddBehaviorSelf", USE_ABILITY) => Some(1),
                (TABLE_ANIMATIONS, "Type", 652 | 660) => Some(1),
                (TABLE_ANIMATIONS, "Type", 650 | 654 | 640) => Some(0),
                (TABLE_ANIMATIONS, "TransitionTo", 650) => Some(652),
                (TABLE_ANIMATIONS, "TransitionTo", 652) => Some(654),
                (TABLE_ANIMATIONS, "TransitionTo", 640 | 654 | 660) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == TABLE_ANIMATIONS && column == "AnimName" && matches!(row, 640 | 650 | 652 | 654 | 660))
                .then(|| format!("anim{row}"))
        }
    }

    /// Calls a script function with the tables.
    fn call_with(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        use crate::machine::{Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut f = Functions::new(w);
        f.data = Some(&Tables);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// AddCommand(o, c) with the tables: at the back, not static, an add behaviour (-1 the
    /// table's, as WR_AddCommand gives it).
    fn wr_add(w: &mut World, o: u32, c: &Value, behaviour: i32) {
        call_with(w, o, 533, &[O(o), c.clone(), I(0), I(0), I(behaviour)]);
    }

    #[test]
    fn the_add_behaviour_soft_hard_and_overridden() {
        let mut w = World::default();
        let c = creature(&mut w);
        let anim = |w: &mut World| call_with(w, c, 569, &[I(650), I(-1), I(1), I(1)]).remove(0);
        let wait = |w: &mut World, s: f32| call_with(w, c, 578, &[F(s)]).remove(0);
        // A wait under way, one queued; a PlayAnimation added soft-clears: the wait under way
        // (interruptible) cleared, the queued one freed with no event, the animation queued.
        let (w1, w2) = (wait(&mut w, 1.0), wait(&mut w, 2.0));
        wr_add(&mut w, c, &w1, 0);
        wr_add(&mut w, c, &w2, 0);
        w.start_next(c);
        let a = anim(&mut w);
        wr_add(&mut w, c, &a, -1);
        assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.iter().map(|c| c.kind).collect::<Vec<_>>(), [PLAY_ANIMATION]);
        // The animation under way: a wait added soft-clears, the animation (not interruptible)
        // goes on and the wait waits behind it.
        w.start_next(c);
        let w3 = wait(&mut w, 3.0);
        wr_add(&mut w, c, &w3, -1);
        assert!(completions(&mut w).is_empty());
        let o = w.get(c).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(PLAY_ANIMATION));
        assert_eq!(o.commands.len(), 1);
        // Overridden with 0: nothing cleared.
        let w4 = wait(&mut w, 4.0);
        wr_add(&mut w, c, &w4, 0);
        assert_eq!(w.get(c).unwrap().commands.len(), 2);
        // A jump (Rubber_JumpHome's) hard-clears: the animation ends with -2, the queue freed,
        // the jump next.
        let here = call_with(&mut w, c, 457, &[O(c)]).remove(0);
        let jump = call_with(&mut w, c, 581, &[here]).remove(0);
        wr_add(&mut w, c, &jump, -1);
        assert_eq!(completions(&mut w), [(PLAY_ANIMATION, CLEARED)]);
        assert_eq!(w.start_next(c).map(|c| c.kind), Some(JUMP_TO_LOCATION));
        assert!(w.get(c).unwrap().commands.is_empty());
        // Overridden with 2 on a wait: hard, the jump under way cleared.
        let w5 = wait(&mut w, 5.0);
        wr_add(&mut w, c, &w5, 2);
        assert_eq!(completions(&mut w), [(JUMP_TO_LOCATION, CLEARED)]);
        // A static command under way stays through a hard clear.
        w.start_next(c);
        w.get_mut(c).unwrap().current.as_mut().unwrap().is_static = true;
        wr_add(&mut w, c, &jump, -1);
        assert!(completions(&mut w).is_empty());
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(WAIT));
    }

    #[test]
    fn the_add_behaviour_of_the_same_kind_and_with_no_tables() {
        let mut w = World::default();
        let c = creature(&mut w);
        // Use Ability: AddBehavior 2, but AddBehaviorSelf 1 behind one of its own kind.
        w.add_command(
            c,
            CommandData {
                kind: USE_ABILITY,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tables);
        assert_eq!(f.add_behaviour(c, USE_ABILITY, -1), 1);
        assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, -1), 2);
        assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, 0), 0);
        f.data = None;
        assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, -1), 0);
        // With no tables a jump is appended, nothing cleared.
        let here = call(&mut w, c, 457, &[O(c)]).remove(0);
        let jump = call(&mut w, c, 581, &[here]).remove(0);
        call(&mut w, c, 533, &[O(c), jump, I(0), I(0), I(-1)]);
        let o = w.get(c).unwrap();
        assert_eq!(
            (o.current.as_ref().map(|c| c.kind), o.commands.len()),
            (Some(USE_ABILITY), 1)
        );
    }

    /// The player's order (QueuePlayerCommand 0x0073D060) takes commands.gda's add behaviour: the Wait
    /// AI_SetPartyAllowedToAttack (ai_main_h_2.nss:3357-3378) gives an idle controlled creature is hard-cleared by a
    /// Use Ability (AddBehavior 2), which goes on at once; behind another ability (AddBehaviorSelf 1) the soft clear
    /// leaves the ability under way and the order waits behind it. Each raises PLAYER_COMMAND_ADDED.
    #[test]
    fn the_players_order_clears_the_ais_wait() {
        let mut w = World::default();
        let c = creature(&mut w);
        // The AI's Wait(AI_DO_NOTHING_DELAY_QUICK), under way.
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                floats: vec![1.0],
                ..CommandData::default()
            },
        );
        w.start_next(c);
        let ability = |n| CommandData {
            kind: USE_ABILITY,
            ints: vec![n],
            ..CommandData::default()
        };
        let due = |w: &mut World| {
            std::iter::from_fn(|| w.next_due())
                .map(|q| (q.event.kind, q.event.ints))
                .collect::<Vec<_>>()
        };
        assert!(queue_player_command(&mut w, c, ability(10000)));
        // The order's event first, as QueueCommand raises it before its clear; the Wait cleared.
        assert_eq!(
            due(&mut w),
            [
                (PLAYER_COMMAND_ADDED, vec![USE_ABILITY]),
                (COMMAND_COMPLETE, vec![WAIT, CLEARED, 0])
            ]
        );
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        let order = o.commands.front().unwrap();
        assert!(order.kind == USE_ABILITY && order.flag(FLAG_PLAYER));
        assert_eq!(w.start_next(c).map(|c| c.ints[0]), Some(10000));
        // Behind one of its own kind: the ability under way goes on, the second queued.
        assert!(queue_player_command(&mut w, c, ability(10001)));
        let o = w.get(c).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.ints[0]), Some(10000));
        assert_eq!(o.commands.iter().map(|c| c.ints[0]).collect::<Vec<_>>(), [10001]);
        assert_eq!(due(&mut w), [(PLAYER_COMMAND_ADDED, vec![USE_ABILITY])]);
        assert!(!queue_player_command(&mut w, 9999, ability(1)));
    }

    /// Each step of a PlayAnimation until it ends: (the animation asked, its seconds) of each
    /// run, the status it ended with and the animation asked on its last step.
    fn steps(ints: [i32; 4], length: &dyn Fn(i32) -> f32) -> (Vec<(Option<i32>, f32)>, i32, Option<i32>) {
        let mut p = PlayingAnimation::new(&CommandData {
            kind: PLAY_ANIMATION,
            ints: ints.to_vec(),
            ..CommandData::default()
        });
        let mut runs = Vec::new();
        loop {
            match p.step(&Tables, length) {
                AnimationStep::Run { play, seconds } => runs.push((play, seconds)),
                AnimationStep::End { status, play } => return (runs, status, play),
            }
            assert!(runs.len() < 10);
        }
    }

    #[test]
    fn play_animation_steps_as_its_sub_action() {
        let length = |a: i32| match a {
            650 => 1.5,
            652 => 2.0,
            654 | 640 => 1.0,
            660 => 3.0,
            _ => 0.0,
        };
        // Lily's prayer, 650 with nLoops -1 and bPlayNext: the enter clip, its loop, then ended
        // with COMMAND_LOOPING on the next step, the loop left playing.
        assert_eq!(
            steps([650, -1, 1, 1], &length),
            (vec![(Some(650), 1.5), (Some(652), 0.0)], LOOPING, None)
        );
        // A loop with nLoops -1: played and ended with 2 on its first step.
        assert_eq!(steps([660, -1, 0, 1], &length), (vec![], LOOPING, Some(660)));
        // nLoops 0 on a loop: 1 at once; 2 loops: twice its length.
        assert_eq!(steps([660, 0, 0, 1], &length), (vec![], SUCCESSFUL, Some(660)));
        assert_eq!(
            steps([660, 2, 0, 1], &length),
            (vec![(Some(660), 6.0)], SUCCESSFUL, None)
        );
        // A one-shot, nLoops not read.
        assert_eq!(
            steps([640, 5, 0, 1], &length),
            (vec![(Some(640), 1.0)], SUCCESSFUL, None)
        );
        // With bPlayNext and 1 loop: enter, the loop once, its exit, then 1.
        assert_eq!(
            steps([650, 1, 1, 1], &length),
            (
                vec![(Some(650), 1.5), (Some(652), 2.0), (Some(654), 1.0)],
                SUCCESSFUL,
                None
            )
        );
        // An animation 0, or one with no row: -3 at once.
        assert_eq!(steps([0, 1, 0, 1], &length), (vec![], INVALID_DATA, None));
        assert_eq!(steps([999, 1, 0, 1], &length), (vec![], INVALID_DATA, None));
        // One the creature lacks (length 0): ended on its first step, 1, or 2 for a loop with
        // nLoops below 0; with bPlayNext its TransitionTo taken up.
        let none = |_: i32| 0.0;
        assert_eq!(steps([640, 1, 0, 1], &none), (vec![], SUCCESSFUL, Some(640)));
        assert_eq!(steps([660, -1, 0, 1], &none), (vec![], LOOPING, Some(660)));
        assert_eq!(steps([650, -1, 1, 1], &none), (vec![(Some(652), 0.0)], LOOPING, None));
        // The quirk: a one-shot with bPlayNext and no TransitionTo plays, then -3.
        assert_eq!(
            steps([640, 1, 1, 1], &length),
            (vec![(Some(640), 1.0), (None, 0.0)], INVALID_DATA, None)
        );
    }

    /// A saved game's load puts the commands back as a queue with new ids, none begun: the host's first step takes the
    /// front, the command that was under way.
    #[test]
    fn restored_commands_are_a_queue_with_new_ids() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = |seconds: f32| CommandData {
            kind: WAIT,
            floats: vec![seconds],
            id: 999,
            ..CommandData::default()
        };
        w.add_command(c, wait(9.0));
        // Of a save with no sub-actions (Paragon's own): the one under way begins again at the front.
        assert!(w.restore_commands(c, Some(wait(0.5)), vec![wait(1.0), wait(2.0)], None));
        assert_eq!(w.get(c).unwrap().commands.len(), 3);
        assert!(w.restore_commands(c, None, vec![wait(1.0), wait(2.0)], None));
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        let ids: Vec<u64> = o.commands.iter().map(|q| q.id).collect();
        assert_eq!(o.commands.iter().map(|q| q.floats[0]).collect::<Vec<_>>(), [1.0, 2.0]);
        assert!(ids.iter().all(|&i| i != 999 && i != 0) && ids[0] != ids[1]);
        let first = w.start_next(c).cloned().expect("the front begins");
        assert_eq!(first.floats, [1.0]);
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert!(!w.restore_commands(OBJECT_INVALID, None, Vec::new(), None));
    }

    /// A save of the original: the command under way comes back as current with its sub-actions, not in the queue, for
    /// the host to resume.
    #[test]
    fn a_restored_command_under_way_resumes_with_its_sub_actions() {
        let mut w = World::default();
        let c = creature(&mut w);
        let wait = |seconds: f32| CommandData {
            kind: WAIT,
            floats: vec![seconds],
            ..CommandData::default()
        };
        let sub = Subaction {
            kind: SUBACTION_WAIT,
            elapsed_ms: 400,
            length_ms: 1000,
            ..Subaction::default()
        };
        assert!(w.restore_commands(c, Some(wait(1.0)), vec![wait(2.0)], Some(vec![sub.clone()])));
        let o = w.get(c).unwrap();
        assert_eq!(o.current.as_ref().map(|q| q.floats[0]), Some(1.0));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.resumed, Some(vec![sub]));
        assert_ne!(o.current.as_ref().unwrap().id, o.commands[0].id);
        // The host's step takes the current command as it is, not the queue's front.
        assert_eq!(w.start_next(c).map(|q| q.floats[0]), Some(1.0));
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        // No command under way: nothing to resume.
        assert!(w.restore_commands(c, None, Vec::new(), Some(vec![Subaction::default()])));
        assert!(w.get(c).unwrap().resumed.is_none());
    }
}
