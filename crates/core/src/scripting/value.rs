//! The values a script's stack holds.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
    /// structure), one cell holding a handle on its elements: a copy of the cell is the same array ([`Elements`]).
    Array(u8, Elements),
}

/// An array's elements, shared by every copy of the array's cell. The exe's `ScriptArray` is a handle on a
/// reference-counted `ScriptArrayRef`, and copying a cell that holds one (`ScriptArray::ScriptArray_copy` 0x00A2D260,
/// from `CVirtualMachineStack::CopyValue` 0x00A2D4E0, `StackPopArray` 0x00A2F520 and `StackPushArray` 0x00A2D7C0) takes
/// another reference to the same elements: an array assigned or passed is the same array, and an element stored through
/// one copy (`WriteArrayElement` 0x00A2EC20 writes into the shared vector) is read through every other. `clone` is that
/// copy; [`Elements::to_vec`] is a copy of the elements themselves.
#[derive(Clone, Debug, Default)]
pub struct Elements(Arc<Mutex<Vec<Value>>>);

impl Elements {
    /// A new array of these elements, shared with no other cell yet.
    pub fn new(elements: Vec<Value>) -> Self {
        Self(Arc::new(Mutex::new(elements)))
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Value>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The elements as they are now, copied out.
    pub fn to_vec(&self) -> Vec<Value> {
        self.lock().clone()
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// The element at `index`, copied out; none past the end.
    pub fn get(&self, index: usize) -> Option<Value> {
        self.lock().get(index).cloned()
    }

    /// Stores `value` at `index` in the array every copy shares, growing it to `index + 1` with `gap` where it is
    /// shorter (`WriteArrayElement` 0x00A2EC20: the vector's resize, then the element written).
    pub fn store(&self, index: usize, value: Value, gap: Value) {
        let mut elements = self.lock();
        if elements.len() <= index {
            elements.resize(index + 1, gap);
        }
        elements[index] = value;
    }
}

/// Two arrays are equal when their elements are, whether or not they are one array.
impl PartialEq for Elements {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.to_vec() == other.to_vec()
    }
}

impl Value {
    /// A new array of `tag` holding `elements`, as a command pushes one (`StackPushArray` 0x00A2D7C0 of a `ScriptArray`
    /// the command has just made).
    pub fn array(tag: u8, elements: Vec<Value>) -> Self {
        Value::Array(tag, Elements::new(elements))
    }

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
/// string, object, resource; 0x50 + n engine structure n, the exe's map `ScriptArray::ElementType`
/// 0x00A2D010); none for a tag of no known group.
///
/// Left: the exe answers any other byte as it stands (`MOV EAX, ECX` at 0x00A2D048). Its two callers, the array
/// store 0x00A2EC20 and the array read 0x00A2F840, pass only the type of a cell that holds an array, and no shipped
/// script reserves an array tagged 0x45 to 0x4F; there both switch on the answer and have no case for it, so nothing
/// is stored or read, as with the None here.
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
            // A new array of its own each time (`StackPushNewArray` 0x00A2F140 makes a `ScriptArray` with its own
            // elements, `ScriptArray::ScriptArray` 0x00A2E920).
            Kind::Array(tag) => Value::array(tag, Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The element type byte `ScriptArray::ElementType` (0x00A2D010) answers for an array tag.
    fn element_type(tag: u8) -> Option<u8> {
        element_kind(tag).map(Kind::byte)
    }

    /// 0x40: `MOV EAX, 0x3` at 0x00A2D02A, an int's type byte.
    #[test]
    fn element_type_of_an_int_array_is_3() {
        assert_eq!(element_type(0x40), Some(TYPE_INT));
        assert_eq!(element_kind(0x40), Some(Kind::Int));
    }

    /// 0x41: `MOV EAX, 0x4` at 0x00A2D030, a float's type byte.
    #[test]
    fn element_type_of_a_float_array_is_4() {
        assert_eq!(element_type(0x41), Some(TYPE_FLOAT));
        assert_eq!(element_kind(0x41), Some(Kind::Float));
    }

    /// 0x42: `MOV EAX, 0x5` at 0x00A2D036, a string's type byte.
    #[test]
    fn element_type_of_a_string_array_is_5() {
        assert_eq!(element_type(0x42), Some(TYPE_STRING));
        assert_eq!(element_kind(0x42), Some(Kind::String));
    }

    /// 0x43: `MOV EAX, 0x6` at 0x00A2D042, an object's type byte.
    #[test]
    fn element_type_of_an_object_array_is_6() {
        assert_eq!(element_type(0x43), Some(TYPE_OBJECT));
        assert_eq!(element_kind(0x43), Some(Kind::Object));
    }

    /// 0x44: `MOV EAX, 0x60` at 0x00A2D03C, a resource's type byte.
    #[test]
    fn element_type_of_a_resource_array_is_0x60() {
        assert_eq!(element_type(0x44), Some(TYPE_RESOURCE));
        assert_eq!(element_kind(0x44), Some(Kind::Resource));
    }

    /// 0x50 to 0x59: the `LEA EAX, [ECX-0x40]` at 0x00A2D014 returned as it stands, the structure's 0x10 to 0x19.
    #[test]
    fn element_type_of_an_engine_array_is_the_tag_less_0x40() {
        for tag in 0x50..=0x59u8 {
            assert_eq!(element_type(tag), Some(tag - 0x40), "tag {tag:#x}");
            assert_eq!(element_kind(tag), Some(Kind::Engine(tag - 0x40)), "tag {tag:#x}");
        }
        assert_eq!(element_type(0x50), Some(0x10));
        assert_eq!(element_type(0x59), Some(0x19));
    }

    /// A value of an array's element type has the type byte the map answers, which the store compares (0x00A2ECA8).
    #[test]
    fn element_type_matches_the_type_byte_of_its_values() {
        let cases = [
            (0x40, Value::Int(1)),
            (0x41, Value::Float(1.0)),
            (0x42, Value::String(Arc::from("s"))),
            (0x43, Value::Object(1)),
            (0x44, Value::Resource(Arc::from("r"))),
            (0x53, Value::Engine(Engine { kind: 0x13, id: 1 })),
        ];
        for (tag, value) in cases {
            assert_eq!(element_type(tag), Some(value.type_byte()), "tag {tag:#x}");
        }
        assert_ne!(element_type(0x40), Some(Value::Float(1.0).type_byte()));
    }
}
