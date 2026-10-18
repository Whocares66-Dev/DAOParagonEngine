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
/// script.ldf's COMMAND_TYPE_EQUIP_ITEM and UNEQUIP_ITEM.
pub const EQUIP_ITEM: i32 = 29;
pub const UNEQUIP_ITEM: i32 = 30;

/// script.ldf's `EVENT_TYPE_COMMAND_COMPLETE`.
pub const COMMAND_COMPLETE: i32 = 36;
/// script.ldf's `COMMAND_SUCCESSFUL`, `COMMAND_FAILED_COMMAND_CLEARED`.
pub const SUCCESSFUL: i32 = 1;
pub const CLEARED: i32 = -2;

/// A place: its area, its position in the game's axes, its facing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Location {
    pub area: u32,
    pub position: [f32; 3],
    pub facing: f32,
}

/// A command: its type and its arguments, each kind by index as the constructor took them (an
/// animation's id, loops, play-next and blend-in; a wait's seconds; a move's location and run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandData {
    /// Which command this is, so `RemoveCommand` finds it in a queue.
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
/// move through places, a fly, a sheathing or a weapon switch by anything not a creature.
fn starts_empty(world: &World, object: u32, c: &CommandData) -> bool {
    let creature = world
        .get(object)
        .is_some_and(|o| o.kind == crate::world::ObjectType::Creature);
    match c.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || c.objects.first().is_none_or(|&t| world.get(t).is_none()),
        MOVE_TO_POINTS | FLY | SHEATHING | SWITCH_WEAPON_SETS => !creature,
        _ => false,
    }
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

impl World {
    /// The object's current command, its queue's first taken as current if it had none: what
    /// the host is to carry out. A command whose start does nothing for the object (`starts_empty`)
    /// completes at once with COMMAND_SUCCESSFUL, its COMMAND_COMPLETE sent, and the next is taken
    /// (the exe completes it on the next step: one frame sooner here).
    pub fn start_next(&mut self, object: u32) -> Option<&CommandData> {
        loop {
            let o = self.get_mut(object)?;
            if o.current.is_some() {
                break;
            }
            let next = o.commands.pop_front()?;
            if starts_empty(self, object, &next) {
                self.command_completed(object, &next, SUCCESSFUL);
                continue;
            }
            self.get_mut(object)?.current = Some(next);
        }
        self.get(object)?.current.as_ref()
    }

    /// Gives an object a command at the back of its queue, as `AddCommand` does; false for no
    /// such object.
    pub fn add_command(&mut self, object: u32, mut command: CommandData) -> bool {
        command.id = self.next_command_id();
        match self.get_mut(object) {
            Some(o) => {
                o.commands.push_back(command);
                true
            }
            None => false,
        }
    }

    /// Whether an object is doing nothing and has nothing queued.
    pub fn idle(&self, object: u32) -> bool {
        self.get(object)
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
    }

    /// Ends the object's current command with a status (`COMMAND_SUCCESSFUL`, a failure) and
    /// sends its script `EVENT_TYPE_COMMAND_COMPLETE`.
    pub fn complete(&mut self, object: u32, status: i32) {
        let Some(o) = self.get_mut(object) else { return };
        let Some(done) = o.current.take() else { return };
        // sf-creatures (#18): CommandMoveToLocation's bDeactivateAtEnd (its int 1): the mover is
        // made inactive where it arrives, its queue cleared as SetObjectActive(FALSE) clears it.
        // UT_ExitDestroy leaves by it (the Wilds' first squirrel, pre200tr_squirrel_run; the
        // camp's gossips). Inferred from script.ldf's signature: the exe's arrival (0x0066F080's
        // command carried out) is not read.
        if status == SUCCESSFUL && done.kind == MOVE_TO_LOCATION && done.ints.get(1).is_some_and(|d| *d != 0) {
            o.active = false;
            o.commands.clear();
        }
        self.command_completed(object, &done, status);
    }

    /// Clears an object's queue and the command under way, which completes as cleared, as the
    /// scripts' ClearAllCommands does (for the host's own orders, a player's click or the remote
    /// control).
    pub fn clear_all_commands(&mut self, object: u32) {
        let Some(o) = self.get_mut(object) else { return };
        o.commands.clear();
        if let Some(c) = o.current.take() {
            self.command_completed(object, &c, CLEARED);
        }
    }

    /// A command ended (the exe's shared end, 0x00746900, which every end handler chains to):
    /// kept as the object's previous command (`GetPreviousCommand`), whether it completed, failed
    /// or was cleared (commands.md); then COMMAND_COMPLETE: int 0 the command's type, 1 the
    /// status, 2 the ability for a use-ability command (`0x00743DD0`, DAOLib dev/ABILITIES.md),
    /// else 0.
    pub(crate) fn command_completed(&mut self, object: u32, done: &CommandData, status: i32) {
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
        event.objects = vec![OBJECT_INVALID; 3];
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
                _ => Location {
                    area: OBJECT_INVALID,
                    ..Location::default()
                },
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

    /// A command or location function, by its number (one `arity` lists).
    pub(crate) fn command_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Locations and places.
            17 => {
                let object = m.pop_object()?;
                m.pop_int()?;
                m.push(Value::Float(self.world.get(object).map_or(0.0, |o| o.facing)));
            }
            18 => {
                let object = m.pop_object()?;
                let facing = m.pop_float()?;
                m.pop_int()?;
                if let Some(o) = self.world.get_mut(object) {
                    o.facing = facing;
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
                let v = self.keep_location(Location { area, position, facing });
                m.push(v);
            }
            455 => {
                // IsLocationValid (0x0065AE20, DAOLib dev/script_commands/locations.md): its area
                // must be an area (GetAreaById), and a location at (0, 0, 0) with an empty
                // orientation is not valid either. A facing here always has a direction, so the
                // second test never fails (a location whose orientation the exe has empty: a
                // default one, GetEventLocation's).
                let l = self.pop_location(m)?;
                let valid = self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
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
                    },
                );
                let v = self.keep_location(l);
                m.push(v);
            }
            458 => {
                // SetLocation (0x0065B3B0, locations.md): at once, not a command; none is queued or
                // cleared, the place not checked for walkable ground. The area changes only to an
                // area: a location whose area is not one (OBJECT_INVALID, a creature's id) still
                // places the object, at its position and facing, in the area it is in. A
                // creature's first entry to an area queuing it EVENT_TYPE_SPAWN (0x006B6BC0, read
                // in outline) is not made: the world's creatures are spawned where they are made.
                let object = m.pop_object()?;
                let l = self.pop_location(m)?;
                let to_area = self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
                if let Some(o) = self.world.get_mut(object) {
                    if to_area {
                        o.area = l.area;
                    }
                    (o.position, o.facing) = (l.position, l.facing);
                }
                self.world.place(object);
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
                m.push(Value::Float(facing_from(l.facing)));
            }
            // The queue.
            533 => {
                let object = m.pop_object()?;
                let c = self.pop_command(m)?;
                let front = m.pop_int()? != 0;
                m.pop_int()?; // bStatic: not read
                let behaviour = m.pop_int()?;
                let added = self.world.get_mut(object).is_some() && c.kind != 0;
                if added {
                    // COMMAND_ADDBEHAVIOR_HARDCLEAR clears the queue and what is under way;
                    // SOFTCLEAR the queue alone (by their names; the engine's doing is not read).
                    if behaviour == 2 {
                        self.clear(object, true);
                    } else if behaviour == 1 {
                        self.clear(object, false);
                    }
                    let o = self.world.get_mut(object).expect("checked above");
                    if front {
                        o.commands.push_front(c);
                    } else {
                        o.commands.push_back(c);
                    }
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
                        self.world.command_completed(object, &current, CLEARED);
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
                let l = self.pop_location(m)?;
                let ints = if command == 559 {
                    vec![m.pop_int()?, m.pop_int()?]
                } else {
                    Vec::new()
                };
                let v = self.keep_command(CommandData {
                    kind: if command == 559 {
                        MOVE_TO_LOCATION
                    } else {
                        JUMP_TO_LOCATION
                    },
                    ints,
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
            // clears the floats and the value is lost (the exe's resize to 0, inferred).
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
                    floats: vec![point[0], point[1], point[2], conjure],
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
                // CommandFly (0x0066F5C0, commands.md): the place to fly to, and the one static
                // command; flag 0 from a second argument script.ldf does not declare (so none).
                let l = self.pop_location(m)?;
                let v = self.keep_command(CommandData {
                    kind: FLY,
                    location: Some(l),
                    flags: vec![false],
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
                    self.world.command_completed(object, &c, CLEARED);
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
                // through engineevents.gda. As any delivery (Functions::deliver): an event type it
                // has switched off or no script runs nothing, and its listeners are told after.
                // The exe does not cut ".ncs" from sName (inferred: such a name does not load);
                // here it is cut, as for HandleEvent.
                let e = self.pop_event(m)?;
                let name = m.pop_string()?;
                let caller = m.caller;
                let name = if name.is_empty() {
                    self.world.get(caller).map(|o| o.script.clone()).unwrap_or_default()
                } else {
                    name.to_string()
                };
                self.deliver(caller, e, &name)?;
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
                // A negative index: the exe takes it unsigned and resizes past it (inferred
                // unsafe); here nothing changes.
                let mut e = self.pop_event(m)?;
                let i = usize::try_from(m.pop_int()?).ok();
                if command == 132 {
                    let l = self.pop_location(m)?;
                    let kept = Location {
                        area: OBJECT_INVALID,
                        position: l.position,
                        facing: 0.0,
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

    /// Clears an object's queue, and with `hard` the command under way, which then completes as
    /// cleared (COMMAND_FAILED_COMMAND_CLEARED; whether the engine sends that event is not read).
    /// Whether there was anything to clear.
    fn clear(&mut self, object: u32, hard: bool) -> bool {
        let Some(o) = self.world.get_mut(object) else {
            return false;
        };
        let had = !o.commands.is_empty() || (hard && o.current.is_some());
        o.commands.clear();
        let current = if hard { o.current.take() } else { None };
        if let Some(c) = current {
            self.world.command_completed(object, &c, CLEARED);
        }
        had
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

    #[test]
    fn equip_and_unequip_do_nothing_and_succeed() {
        // commands.md: their start adds no sub-action, so they complete with success at once.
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
        // A fly is static: not cleared while under way.
        let here = call(&mut w, c, 457, &[O(c)]).remove(0);
        let fly = call(&mut w, c, 811, &[here]).remove(0);
        assert!(command(&w, &fly).is_static);
        add(&mut w, c, &fly);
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
}
