//! The values a script's stack holds.

use crate::world::state::engine_structures::{EngineData, structures_equal};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

static EMPTY_TEXT: LazyLock<Arc<str>> = LazyLock::new(|| Arc::from(""));

/// Concatenates two owned strings directly into their shared allocation.
pub(super) fn concat_text(a: Arc<str>, b: Arc<str>) -> Arc<str> {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let mut bytes = Arc::<[u8]>::new_uninit_slice(a.len() + b.len());
    let (left, right) = Arc::get_mut(&mut bytes).expect("new allocation").split_at_mut(a.len());
    left.write_copy_of_slice(a.as_bytes());
    right.write_copy_of_slice(b.as_bytes());
    // SAFETY: Both slices were initialized. Their concatenation is UTF-8, and [u8] and str have
    // the same layout and byte-length metadata.
    unsafe { Arc::from_raw(Arc::into_raw(bytes.assume_init()) as *const str) }
}

/// The object no object is: -1. The script VM's CONST of an object (`CVirtualMachine::RunScriptChunk` 0x00A301B0, case
/// 4 with type 6) pushes 0xFFFFFFFF for the operand 1 (`StackPushObject(-1)`) and for the operand 0 (`OBJECT_SELF`)
/// when the run has no self; `GetArea` and the engine's lookups mean "none" by it too (DAOLib `src/dao/ObjectId.h`).
pub const OBJECT_INVALID: u32 = 0xFFFF_FFFF;

/// An object id as a script or a save holds it, as a record keeps it: none for [`OBJECT_INVALID`] or `0` (DAO object
/// IDs start at `1`, so `0` is never a valid object).
pub fn object_from_script(id: u32) -> Option<u32> {
    (id != 0 && id != OBJECT_INVALID).then_some(id)
}

/// One of the engine's structures (an event, a location, a command, an effect, an item property, a player) as a cell
/// holds it: its type byte as the instructions give it, and the structure, none for the null one. A copy of the cell is
/// a copy of the structure (`CopyGameDefinedStructure` 0x00674AF0), shared until dropped with the last cell, variable
/// or event that holds it ([`crate::world::state::engine_structures`]). `==` is Rust's, field for field; the script's
/// EQUAL is [`Engine::script_equals`].
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub kind: u8,
    pub data: Option<Arc<EngineData>>,
}

impl Engine {
    /// A structure of this type byte.
    pub fn new(kind: u8, data: EngineData) -> Self {
        Self {
            kind,
            data: Some(Arc::new(data)),
        }
    }

    /// The null structure of this type byte (a cell `RSADD` reserves, a getter's answer for none).
    pub const fn null(kind: u8) -> Self {
        Self { kind, data: None }
    }

    /// A player by its handle; 0 is the null player.
    pub fn player(handle: u64) -> Self {
        use crate::world::objects::script_commands::PLAYER;
        if handle == 0 {
            Self::null(PLAYER)
        } else {
            Self::new(PLAYER, EngineData::Player(handle))
        }
    }

    /// The structure, none for the null one.
    pub fn data(&self) -> Option<&EngineData> {
        self.data.as_deref()
    }

    /// A player's handle, 0 for the null player or another structure.
    pub fn player_handle(&self) -> u64 {
        match self.data() {
            Some(EngineData::Player(h)) => *h,
            _ => 0,
        }
    }

    /// Whether the script's EQUAL finds the two equal (`CompareGameDefinedStructure` 0x00652CF0): both not null, and
    /// equal as their type compares them ([`structures_equal`]); a null one is equal to nothing, another null too.
    pub fn script_equals(&self, other: &Self) -> bool {
        match (self.data(), other.data()) {
            (Some(a), Some(b)) => structures_equal(a, b),
            _ => false,
        }
    }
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
        self.store_with_gap(index, value, || gap);
    }

    pub(super) fn store_with_gap(&self, index: usize, value: Value, gap: impl FnOnce() -> Value) {
        let mut elements = self.lock();
        if let Some(element) = elements.get_mut(index) {
            *element = value;
        } else {
            // Include the new element in the reservation so a sparse write grows the buffer once.
            let additional = index - elements.len() + 1;
            if additional > 1 {
                elements.reserve(additional);
                elements.resize(index, gap());
            }
            elements.push(value);
        }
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
    pub fn array(tag: u8, elements: Vec<Self>) -> Self {
        Self::Array(tag, Elements::new(elements))
    }

    /// The int a cell holds, as an instruction that takes one reads it.
    pub fn int(&self) -> Option<i32> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn float(&self) -> Option<f32> {
        match self {
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn object(&self) -> Option<u32> {
        match self {
            Self::Object(o) => Some(*o),
            _ => None,
        }
    }

    /// The type byte the exe's stack keeps for the cell (`Kind::of`'s inverse): the value's type, which the array store
    /// compares with the array's element type (`CVirtualMachineStack::WriteArrayElement` 0x00A2EC20, at 0x00A2ECA8).
    pub fn type_byte(&self) -> u8 {
        match self {
            Self::Int(_) => Kind::Int.byte(),
            Self::Float(_) => Kind::Float.byte(),
            Self::String(_) => Kind::String.byte(),
            Self::Object(_) => Kind::Object.byte(),
            Self::Engine(e) => e.kind,
            Self::Resource(_) => Kind::Resource.byte(),
            Self::Array(tag, _) => *tag,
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

/// The tags of an array of ints, floats, strings, objects and resources ([`element_kind`]).
pub(crate) const INTS: u8 = 0x40;
pub(crate) const FLOATS: u8 = 0x41;
pub(crate) const STRINGS: u8 = 0x42;
pub(crate) const OBJECTS: u8 = 0x43;
pub(crate) const RESOURCES: u8 = 0x44;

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
        INTS => Kind::Int,
        FLOATS => Kind::Float,
        STRINGS => Kind::String,
        OBJECTS => Kind::Object,
        RESOURCES => Kind::Resource,
        0x50..=0x59 => Kind::Engine(tag - 0x40),
        _ => return None,
    })
}

impl Kind {
    /// The kind of a type byte; None for one this machine does not know.
    pub fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            TYPE_INT => Self::Int,
            TYPE_FLOAT => Self::Float,
            TYPE_STRING => Self::String,
            TYPE_OBJECT => Self::Object,
            0x10..=0x19 => Self::Engine(byte),
            TYPE_RESOURCE => Self::Resource,
            0x40..=0x59 => Self::Array(byte),
            _ => return None,
        })
    }

    /// The type byte of a kind (`Kind::of`'s inverse): 3 int, 4 float, 5 string, 6 object, the engine structure's own,
    /// 0x60 a resource, the array's own tag.
    pub fn byte(self) -> u8 {
        match self {
            Self::Int => TYPE_INT,
            Self::Float => TYPE_FLOAT,
            Self::String => TYPE_STRING,
            Self::Object => TYPE_OBJECT,
            Self::Engine(byte) | Self::Array(byte) => byte,
            Self::Resource => TYPE_RESOURCE,
        }
    }

    /// The value `RSADD` reserves: 0, 0.0, the empty string, no object, the null handle (id 0). For an effect and an
    /// itemproperty the exe's structure factory returns null too (0x00A30700 → 0x00A2D920 → 0x00674AF0, 0 at
    /// 0x00674C5B; DAOLib dev/script_commands/effect_access.md "The factory returns null"), which the effect functions
    /// answer as a null effect, not as a type-0 one.
    pub fn default_value(self) -> Value {
        match self {
            Self::Int => Value::Int(0),
            Self::Float => Value::Float(0.0),
            Self::String => Value::String(Arc::clone(&EMPTY_TEXT)),
            Self::Object => Value::Object(OBJECT_INVALID),
            Self::Engine(kind) => Value::Engine(Engine::null(kind)),
            Self::Resource => Value::Resource(Arc::clone(&EMPTY_TEXT)),
            // A new array of its own each time (`StackPushNewArray` 0x00A2F140 makes a `ScriptArray` with its own
            // elements, `ScriptArray::ScriptArray` 0x00A2E920).
            Self::Array(tag) => Value::array(tag, Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concat_text_preserves_utf8_and_reuses_empty_operands() {
        let left = Arc::<str>::from("hé");
        let right = Arc::<str>::from("🦀");
        assert_eq!(&*concat_text(left.clone(), right.clone()), "hé🦀");
        assert!(Arc::ptr_eq(&concat_text(left.clone(), Arc::clone(&EMPTY_TEXT)), &left));
        assert!(Arc::ptr_eq(
            &concat_text(Arc::clone(&EMPTY_TEXT), right.clone()),
            &right
        ));
    }

    /// `Kind::of` matches `RunScriptChunk`'s `RSADD` type switch (`0x00A30700..0x00A307E5`):
    /// scalars 3..=6, engine structures `0x10..=0x19` (`lea eax, [ebx-0x10]; cmp eax, 9` at `0x00A307BE`),
    /// resource `0x60` (`0x00A3075C`), and arrays `0x40..=0x59` (`0x00A307D2..0x00A307DA`).
    #[test]
    fn kind_of_matches_exe_type_table() {
        for byte in 0..=u8::MAX {
            let expected = match byte {
                3 => Some(Kind::Int),
                4 => Some(Kind::Float),
                5 => Some(Kind::String),
                6 => Some(Kind::Object),
                0x10..=0x19 => Some(Kind::Engine(byte)),
                0x40..=0x59 => Some(Kind::Array(byte)),
                0x60 => Some(Kind::Resource),
                _ => None,
            };
            assert_eq!(Kind::of(byte), expected, "type byte {byte:#04x}");
            if let Some(kind) = expected {
                assert_eq!(kind.byte(), byte);
                assert_eq!(kind.default_value().type_byte(), byte);
            }
        }
        assert_eq!(Kind::Object.default_value(), Value::Object(OBJECT_INVALID));
        assert_eq!(Kind::Int.default_value(), Value::Int(0));
        assert_eq!(Kind::Float.default_value(), Value::Float(0.0));
        assert_eq!(Kind::String.default_value(), Value::String(Arc::from("")));
        assert_eq!(Kind::Resource.default_value(), Value::Resource(Arc::from("")));
    }

    /// `element_kind` matches `ScriptArray::ElementType` (`0x00A2D010..0x00A2D04A`):
    /// `0x40..=0x44` map to `3, 4, 5, 6, 0x60`, `0x50..=0x59` map to `0x10..=0x19`, and `0x45..=0x4F` have no case.
    #[test]
    fn element_kind_matches_script_array_element_type() {
        assert_eq!(element_kind(INTS), Some(Kind::Int));
        assert_eq!(element_kind(FLOATS), Some(Kind::Float));
        assert_eq!(element_kind(STRINGS), Some(Kind::String));
        assert_eq!(element_kind(OBJECTS), Some(Kind::Object));
        assert_eq!(element_kind(RESOURCES), Some(Kind::Resource));
        for tag in 0x45..=0x4F {
            assert_eq!(element_kind(tag), None, "gap tag {tag:#04x}");
        }
        for offset in 0..=9 {
            assert_eq!(element_kind(0x50 + offset), Some(Kind::Engine(0x10 + offset)));
        }
    }

    /// `Engine::script_equals` (`CompareGameDefinedStructure` `0x00652CF0`) never equates null structures,
    /// and `Elements` shares storage across clones (`ScriptArray_copy` `0x00A2D260`) while resizing gaps
    /// (`WriteArrayElement` `0x00A2EC20`).
    #[test]
    fn engine_script_equals_and_elements_sharing() {
        let p0 = Engine::player(0);
        let p1 = Engine::player(42);
        let p1_copy = Engine::player(42);
        let p2 = Engine::player(99);
        assert!(p0.data().is_none());
        assert_eq!(p0.player_handle(), 0);
        assert_eq!(p1.player_handle(), 42);
        assert!(!p0.script_equals(&p0));
        assert!(!p0.script_equals(&p1));
        assert!(p1.script_equals(&p1_copy));
        assert!(!p1.script_equals(&p2));

        let a = Elements::new(vec![Value::Int(10)]);
        let b = a.clone();
        b.store(3, Value::Int(99), Value::Int(0));
        assert_eq!(a.len(), 4);
        assert_eq!(a.get(1), Some(Value::Int(0)));
        assert_eq!(a.get(3), Some(Value::Int(99)));
        assert_eq!(a.get(4), None);

        let distinct = Elements::new(vec![Value::Int(10), Value::Int(0), Value::Int(0), Value::Int(99)]);
        assert_eq!(a, distinct);
    }
}
