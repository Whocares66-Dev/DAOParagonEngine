use crate::scripting::value::object_from_script;

/// A field's value as the walkers carry it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Flag(bool),
    Int(i32),
    Object(Option<u32>),
    MaybeInt(Option<i32>),
    /// A flag that may be unset.
    MaybeFlag(Option<bool>),
    /// A text.
    Text(String),
    /// A talk-table string: its strref and its text.
    Tlk(crate::world::state::object::TlkString),
    /// A float (`GetFloat`, `SetFloat`).
    Float(f32),
    /// The floats of a vector or a quaternion, in the file's order (x, y, z, then w).
    Floats(Vec<f32>),
    /// A held record's fields, each by its name.
    Record(Vec<(&'static str, Self)>),
}

impl Value {
    /// A whole number read: the int, a flag as 1 or 0, an object as its script id; none for any other value.
    pub fn as_int(&self) -> Option<i32> {
        match *self {
            Self::Int(v) => Some(v),
            Self::Flag(b) => Some(i32::from(b)),
            Self::Object(o) => Some(o.map_or(crate::scripting::value::OBJECT_INVALID as i32, |id| id as i32)),
            _ => None,
        }
    }

    /// A byte read as a flag (`GetUInt8(..) != 0`, the exe's `SETNZ`); none for a value that is no whole number.
    pub fn as_flag(&self) -> Option<bool> {
        self.as_int().map(|v| v != 0)
    }

    /// A float read; none for any other value.
    pub fn as_float(&self) -> Option<f32> {
        match *self {
            Self::Float(v) => Some(v),
            _ => None,
        }
    }

    /// The floats of a vector or quaternion read; none for any other value.
    pub fn as_floats(&self) -> Option<&[f32]> {
        match self {
            Self::Floats(v) => Some(v),
            _ => None,
        }
    }

    /// A text read; none for any other value.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }

    /// A talk-table string read; none for any other value.
    pub fn as_tlk(&self) -> Option<&crate::world::state::object::TlkString> {
        match self {
            Self::Tlk(t) => Some(t),
            _ => None,
        }
    }

    /// The value as the int word a list that names fields by a string holds it (a template's, an instance's, a save's):
    /// a flag 1 or 0, an object its id; no object and an int not set have none, as such a list leaves them out. A held
    /// record has none.
    pub fn word(&self) -> Option<i32> {
        match *self {
            Self::Flag(b) => Some(i32::from(b)),
            Self::Int(v) => Some(v),
            Self::Object(o) => o.map(|id| id as i32),
            Self::MaybeInt(v) => v,
            Self::MaybeFlag(v) => v.map(i32::from),
            Self::Text(_) | Self::Tlk(_) | Self::Float(_) | Self::Floats(_) | Self::Record(_) => None,
        }
    }
}

/// A field's Rust type as a handle reads and writes it: taken from the value a source gives at the field's width, and
/// given to a sink as one.
pub trait FieldValue: Sized {
    /// The field's value from the value read; none for a value of another kind.
    fn from_value(v: &Value) -> Option<Self>;
    /// The value written.
    fn to_value(&self) -> Value;
}

impl FieldValue for i32 {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_int()
    }
    fn to_value(&self) -> Value {
        Value::Int(*self)
    }
}

/// A byte flag: read as `!= 0` (the exe's `SETNZ`), written as 1 or 0.
impl FieldValue for bool {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_flag()
    }
    fn to_value(&self) -> Value {
        Value::Flag(*self)
    }
}

impl FieldValue for f32 {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_float()
    }
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
}

impl FieldValue for String {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_text().map(str::to_owned)
    }
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}

impl FieldValue for crate::world::state::object::TlkString {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_tlk().cloned()
    }
    fn to_value(&self) -> Value {
        Value::Tlk(self.clone())
    }
}

/// An object reference: OBJECT_INVALID read as none.
impl FieldValue for Option<u32> {
    fn from_value(v: &Value) -> Option<Self> {
        v.as_int().map(|id| object_from_script(id as u32))
    }
    fn to_value(&self) -> Value {
        Value::Object(*self)
    }
}

/// A vector of three floats (`ReadVector3ById`, `SetVector3`).
impl FieldValue for crate::math::Vec3 {
    fn from_value(v: &Value) -> Option<Self> {
        match v.as_floats()? {
            &[x, y, z] => Some(Self::new(x, y, z)),
            _ => None,
        }
    }
    fn to_value(&self) -> Value {
        Value::Floats(self.to_array().to_vec())
    }
}

/// A quaternion, x, y, z, then w (`GetQuaternion`, `SetQuaternion`).
impl FieldValue for crate::math::Quat {
    fn from_value(v: &Value) -> Option<Self> {
        match v.as_floats()? {
            &[x, y, z, w] => Some(Self::from_array([x, y, z, w])),
            _ => None,
        }
    }
    fn to_value(&self) -> Value {
        Value::Floats(self.to_array().to_vec())
    }
}
