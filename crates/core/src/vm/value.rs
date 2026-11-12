//! The values a script's stack holds.

use std::sync::Arc;

/// The object no object is: -1. The script VM's CONST of an object (`CVirtualMachine::RunScriptChunk` 0x00A301B0, case 4 with
/// type 6) pushes 0xFFFFFFFF for the operand 1 (`StackPushObject(-1)`) and for the operand 0 (`OBJECT_SELF`) when the run
/// has no self; `GetArea` and the engine's lookups mean "none" by it too (DAOLib `src/dao/ObjectId.h`).
pub const OBJECT_INVALID: u32 = 0xFFFF_FFFF;

/// A handle to one of the engine's structures (an effect, an event, a location, a command, ...),
/// which the host keeps: its type byte as the instructions give it, and the host's own id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Engine {
    pub kind: u8,
    pub id: u64,
}

/// One cell of the stack. A vector is three floats, a struct its fields in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    String(Arc<str>),
    Object(u32),
    Engine(Engine),
    /// A resource's name (type byte 0x60), held as a string and compared by its text.
    Resource(Arc<str>),
    /// An array (0x40 to 0x44 of int, float, string, object, resource; 0x50 and up of an engine
    /// structure), one cell holding its elements. Copied with its cell, as a string is (that the
    /// exe copies an array and does not share it is taken, not read).
    Array(u8, Vec<Value>),
}

impl Value {
    /// The int a cell holds, as an instruction that takes one reads it.
    pub fn int(&self) -> Option<i32> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn float(&self) -> Option<f32> {
        match self {
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn string(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn object(&self) -> Option<u32> {
        match self {
            Value::Object(o) => Some(*o),
            _ => None,
        }
    }

    /// The type byte the exe's stack keeps for the cell (`Kind::of`'s inverse): the value's type, which the array store
    /// compares with the array's element type (`CVirtualMachineStack::WriteArrayElement` 0x00A2EC20, at 0x00A2ECA8).
    pub fn type_byte(&self) -> u8 {
        match self {
            Value::Int(_) => Kind::Int.byte(),
            Value::Float(_) => Kind::Float.byte(),
            Value::String(_) => Kind::String.byte(),
            Value::Object(_) => Kind::Object.byte(),
            Value::Engine(e) => e.kind,
            Value::Resource(_) => Kind::Resource.byte(),
            Value::Array(tag, _) => *tag,
        }
    }
}

/// An int's type byte on the exe's script stack: what `ScriptArray::ElementType` 0x00A2D010 answers for an int array
/// (`MOV EAX, 0x3` at 0x00A2D02A).
const TYPE_INT: u8 = 3;
/// A float's type byte: `ElementType` 0x00A2D010 for a float array (`MOV EAX, 0x4` at 0x00A2D030).
const TYPE_FLOAT: u8 = 4;
/// A string's type byte: `ElementType` 0x00A2D010 for a string array (`MOV EAX, 0x5` at 0x00A2D036).
const TYPE_STRING: u8 = 5;
/// An object's type byte: `ElementType` 0x00A2D010 for an object array (`MOV EAX, 0x6` at 0x00A2D042).
const TYPE_OBJECT: u8 = 6;
/// A resource's type byte: `ElementType` 0x00A2D010 for a resource array (`MOV EAX, 0x60` at 0x00A2D03C).
const TYPE_RESOURCE: u8 = 0x60;

/// A type as `RSADD` and the unary instructions name it, by their type byte: 3 int, 4 float,
/// 5 string, 6 object, 0x10 and up the engine's structures (NWN's numbering). Dragon Age's
/// script.ldf declares six: 0 event, 1 location, 2 command, 3 effect, 4 itemproperty, 5 player;
/// Its other type bytes (DAOLib dev/NCS.md, lib-agent-2's reading of the exe's loop): 0x60 a
/// resource, 0x40 to 0x59 an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Float,
    String,
    Object,
    Engine(u8),
    Resource,
    Array(u8),
}

/// An array's element type by the array's tag (DAOLib dev/NCS.md: 0x40 to 0x44 int, float,
/// string, object, resource; 0x50 + n engine structure n, the exe's map at 0x00A2D010); none for
/// a tag of no known group.
pub(crate) fn element_kind(tag: u8) -> Option<Kind> {
    Some(match tag {
        0x40 => Kind::Int,
        0x41 => Kind::Float,
        0x42 => Kind::String,
        0x43 => Kind::Object,
        0x44 => Kind::Resource,
        0x50..=0x59 => Kind::Engine(tag - 0x40),
        _ => return None,
    })
}

impl Kind {
    /// The kind of a type byte; None for one this machine does not know.
    pub fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            TYPE_INT => Kind::Int,
            TYPE_FLOAT => Kind::Float,
            TYPE_STRING => Kind::String,
            TYPE_OBJECT => Kind::Object,
            0x10..=0x1F => Kind::Engine(byte),
            TYPE_RESOURCE => Kind::Resource,
            0x40..=0x59 => Kind::Array(byte),
            _ => return None,
        })
    }

    /// The type byte of a kind (`Kind::of`'s inverse): 3 int, 4 float, 5 string, 6 object, the engine structure's own, 0x60 a
    /// resource, the array's own tag.
    pub fn byte(self) -> u8 {
        match self {
            Kind::Int => TYPE_INT,
            Kind::Float => TYPE_FLOAT,
            Kind::String => TYPE_STRING,
            Kind::Object => TYPE_OBJECT,
            Kind::Engine(byte) | Kind::Array(byte) => byte,
            Kind::Resource => TYPE_RESOURCE,
        }
    }

    /// The value `RSADD` reserves: 0, 0.0, the empty string, no object, the null handle (id 0). For an effect and an
    /// itemproperty the exe's structure factory returns null too (0x00A30700 → 0x00A2D920 → 0x00674AF0, 0 at
    /// 0x00674C5B; DAOLib dev/script_commands/effect_access.md "The factory returns null"), which the effect functions
    /// answer as a null effect, not as a type-0 one.
    pub fn default_value(self) -> Value {
        match self {
            Kind::Int => Value::Int(0),
            Kind::Float => Value::Float(0.0),
            Kind::String => Value::String(Arc::from("")),
            Kind::Object => Value::Object(OBJECT_INVALID),
            Kind::Engine(kind) => Value::Engine(Engine { kind, id: 0 }),
            Kind::Resource => Value::Resource(Arc::from("")),
            Kind::Array(tag) => Value::Array(tag, Vec::new()),
        }
    }
}
