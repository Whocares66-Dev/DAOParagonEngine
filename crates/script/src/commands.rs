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
        let Some(done) = self.get_mut(object).and_then(|o| o.current.take()) else {
            return;
        };
        self.command_completed(object, done.kind, status);
    }

    pub(crate) fn command_completed(&mut self, object: u32, kind: i32, status: i32) {
        let mut event = EventData::new(COMMAND_COMPLETE);
        event.creator = object;
        event.target = object;
        event.ints = vec![kind, status, 0];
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
            self.world.command_completed(object, c.kind, CLEARED);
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
        _ => return None,
    })
}
