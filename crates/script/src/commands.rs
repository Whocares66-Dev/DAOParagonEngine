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
use crate::world::{EngineData, World};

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
}

fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

impl World {
    /// The object's current command, its queue's first taken as current if it had none: what
    /// the host is to carry out.
    pub fn start_next(&mut self, object: u32) -> Option<&CommandData> {
        let o = self.get_mut(object)?;
        if o.current.is_none() {
            o.current = o.commands.pop_front();
        }
        o.current.as_ref()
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
        o.previous = Some(done.clone());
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

    /// COMMAND_COMPLETE: int 0 the command's type, 1 the status, 2 the ability for a use-ability
    /// command (`0x00743DD0`, DAOLib dev/ABILITIES.md), else 0.
    pub(crate) fn command_completed(&mut self, object: u32, done: &CommandData, status: i32) {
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

    fn keep_command(&mut self, mut c: CommandData) -> Value {
        c.id = self.world.next_command_id();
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
                let l = self.pop_location(m)?;
                m.push(Value::Int(self.world.get(l.area).is_some().into()));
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
                let object = m.pop_object()?;
                let l = self.pop_location(m)?;
                if let Some(o) = self.world.get_mut(object) {
                    (o.area, o.position, o.facing) = (l.area, l.position, l.facing);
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
                let l = self.pop_location(m)?;
                m.push(Value::Float(l.facing));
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
                let object = m.pop_object()?;
                let c = self.pop_command(m)?;
                if let Some(o) = self.world.get_mut(object) {
                    o.commands.retain(|q| q.id != c.id);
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
                let object = m.pop_object()?;
                let index = if command == 536 { m.pop_int()? } else { -1 };
                let c = self.world.get(object).and_then(|o| {
                    if index < 0 {
                        o.current.clone()
                    } else {
                        o.commands.get(index as usize).cloned()
                    }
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
                let target = m.pop_object()?;
                let run = m.pop_int()?;
                let min = m.pop_float()?;
                let original = m.pop_int()?;
                let max = m.pop_float()?;
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_OBJECT,
                    ints: vec![run, original],
                    floats: vec![min, max],
                    objects: vec![target],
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
            // SetCommandInt, SetCommandFloat, SetCommandObject: the command with an argument set
            // (SetCommandInt returns nothing in script.ldf, the others the command).
            545 | 547 | 551 => {
                let mut c = self.pop_command(m)?;
                let value = m.pop()?;
                let i = usize::try_from(m.pop_int()?).map_err(|_| "a negative command index")?;
                match (command, value) {
                    (545, Value::Int(v)) => put(&mut c.ints, i, 0, v),
                    (547, Value::Float(v)) => put(&mut c.floats, i, 0.0, v),
                    (551, Value::Object(v)) => put(&mut c.objects, i, OBJECT_INVALID, v),
                    (_, v) => return Err(format!("SetCommand ({command}) given {v:?}")),
                }
                if command != 545 {
                    let v = self.keep_command(c);
                    m.push(v);
                }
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
                let run = m.pop_int()?;
                let first = m.pop_int()?;
                let looped = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_POINTS,
                    ints: vec![run, first, looped],
                    locations,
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
                let target = m.pop_object()?;
                let away = m.pop_float()?;
                let run = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: MOVE_AWAY_FROM_OBJECT,
                    ints: vec![run],
                    floats: vec![away],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            811 => {
                let l = self.pop_location(m)?;
                let v = self.keep_command(CommandData {
                    kind: FLY,
                    location: Some(l),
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
                // Sheathing, with whether it sheathes (1) or draws (0).
                let v = self.keep_command(CommandData {
                    kind: SHEATHING,
                    ints: vec![i32::from(command == 158)],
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
                let target = m.pop_object()?;
                let dialog = m.pop_string()?.to_string();
                let v = self.keep_command(CommandData {
                    kind: START_CONVERSATION,
                    objects: vec![target],
                    strings: vec![dialog],
                    ..CommandData::default()
                });
                m.push(v);
            }
            587 => {
                // InteractWithObject gives the creature an interaction at once (as a command at
                // the front of its queue: how the engine runs it is not read).
                let creature = m.pop_object()?;
                let target = m.pop_object()?;
                let ints = (0..5).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
                let c = CommandData {
                    kind: INTERACT,
                    ints,
                    objects: vec![target],
                    ..CommandData::default()
                };
                let id = self.world.next_command_id();
                if let Some(o) = self.world.get_mut(creature) {
                    o.commands.push_front(CommandData { id, ..c });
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
                let object = m.pop_object()?;
                let index = m.pop_int()?;
                if let (Some(o), Ok(i)) = (self.world.get_mut(object), usize::try_from(index))
                    && i < o.commands.len()
                {
                    o.commands.remove(i);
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
            // Whether the player gave it, and its priority: no command is the player's yet, and
            // priorities are not read.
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
                let target = m.pop_object()?;
                let listener = m.pop_object()?;
                let kind = m.pop_int()?;
                if command == 124 {
                    self.world.listen(target, listener, kind);
                } else {
                    self.world.unlisten(target, listener, kind);
                }
            }
            133 => {
                let e = self.pop_event(m)?;
                let name = m.pop_string()?;
                self.handle_event(m.caller, e, &name)?;
            }
            // The running script: its name, and as a resource with its extension.
            145 => m.push(Value::String(m.script.clone().into())),
            308 => m.push(Value::Resource(format!("{}.ncs", m.script).into())),
            // Events' locations and resources.
            131 | 735 => {
                let e = self.pop_event(m)?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                if command == 131 {
                    let l = e.locations.get(i).copied().unwrap_or(Location {
                        area: OBJECT_INVALID,
                        ..Location::default()
                    });
                    let v = self.keep_location(l);
                    m.push(v);
                } else {
                    m.push(Value::Resource(e.resources.get(i).cloned().unwrap_or_default().into()));
                }
            }
            132 | 734 => {
                let mut e = self.pop_event(m)?;
                let i = usize::try_from(m.pop_int()?).map_err(|_| "a negative event index")?;
                if command == 132 {
                    let l = self.pop_location(m)?;
                    put(
                        &mut e.locations,
                        i,
                        Location {
                            area: OBJECT_INVALID,
                            ..Location::default()
                        },
                        l,
                    );
                } else {
                    let r = m.pop_string()?.to_string();
                    put(&mut e.resources, i, String::new(), r);
                }
                let v = self.event_value(e);
                m.push(v);
            }
            122 => {
                let object = m.pop_object()?;
                let script = m.pop_string()?;
                let stem = script.strip_suffix(".ncs").unwrap_or(&script).to_owned();
                if let Some(o) = self.world.get_mut(object) {
                    o.script = stem;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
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
