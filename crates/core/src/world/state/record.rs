//! A record's declaration: the fields of one exe class that change and are read together, named once beside their
//! struct, so that what reads or writes a record by name walks the declaration and names no field itself.
//!
//! A record is a struct of typed fields with the class constructor's values as its `Default` (each field's doc gives
//! its offset and that value). Beside it, one [`record!`](crate::record) block lists its fields, a line a field: its
//! name, its kind, and where the exe's readers and writers find it: its template label and width (`template "PickLock"
//! I32`, as the class's `ReadFields` reads the GFF3 template by name), its save label and width (`save OBJECT_PICK_LOCK
//! I32`, a constant of [`crate::save::labels`], as the class's `SaveToStruct` and `LoadFromStruct` write and read the
//! GFF4 struct), and `setter HANDLE` where the class's load hands the field to a setter that does more than store it.
//! The block makes the record's [`Record::FIELDS`] and, for each setter's field, its [`Handle`] (`Durability::HEALTH`),
//! with which the class's own code reads that field alone. The walkers read the declaration and nothing else names a
//! field:
//! - [`view`]: every field's value by its name, a held record's as a nested list, as the remote control prints an
//!   object;
//! - [`set`]: one field stored by its dotted path (`"key.name"`), as the remote control's setter stores one;
//! - [`read_template`] and [`read_save`]: each field with a label of that side asked of a [`Source`] at its width and
//!   stored where the source has it, left as it stands where it has none (the exe's `ReadField*` and `Get*` with the
//!   current value as the default, and its `HasField` guards); a setter's field is left to the class's code;
//! - [`write_save`]: each field with a save label set into a [`Sink`] at its width, a setter's field too, wherever the
//!   struct's template has the label (the exe's `HasField` guard; the template places the fields, so the order is not
//!   the walker's).
//!
//! A store through [`set`] or a read walker is a plain store. Where the exe writes a field through a setter that does
//! more (`SetImmortal`, `SetCurrentHealth`), that setter is the rule's, and a caller that wants it runs it.
//!
//! The kinds are the fields' Rust types as the exe types them: [`Value::Flag`] a byte flag (`bool`), [`Value::Int`] an
//! int (`i32`), [`Value::Float`] a float (`f32`), [`Value::Object`] an object reference (`Option<u32>`, none for
//! OBJECT_INVALID), [`Value::MaybeInt`] an int with the flag that says it is set (`Option<i32>`), [`Value::MaybeFlag`]
//! a flag that may be unset (`Option<bool>`), [`Value::Text`] a text (`String`), [`Value::Tlk`] a talk-table string
//! (the exe's `LocString`), [`Value::Record`] a record held inside this one.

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

/// A field's label in a source: by name in a template (GFF3, `ReadFieldINT(.., "PickLock", ..)`), by number in a save
/// (GFF4, `GetRawDword(0x3F82, ..)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    Name(&'static str),
    Number(u32),
}

/// The width the exe's call reads or writes a field at: a whole number of 8, 16 or 32 bits, signed or not
/// (`GetUInt8`, `ReadFieldSHORT`, `SetInt32`, ...), a float (`GetFloat`, `ReadFieldFLOAT`), a vector of three floats
/// (`ReadVector3ById`, `SetVector3`), a quaternion (`GetQuaternion`, `SetQuaternion`), a text, or a talk-table string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    Vec3,
    Quat,
    Text,
    Tlk,
}

impl Width {
    /// A whole number as a read at this width gives it: its low bits, signed or not as the width is, as the record's
    /// int holds it (a `U32` keeps its bits).
    pub fn narrow(self, v: i64) -> i32 {
        match self {
            Self::U8 => i32::from(v as u8),
            Self::I16 => i32::from(v as i16),
            Self::U16 => i32::from(v as u16),
            _ => v as i32,
        }
    }

    /// How many floats a field of this width holds: one, three, four; none for a width that holds no floats.
    pub fn floats(self) -> Option<usize> {
        match self {
            Self::F32 => Some(1),
            Self::Vec3 => Some(3),
            Self::Quat => Some(4),
            _ => None,
        }
    }
}

/// A struct of fields by label: a template's (GFF3, by name) or a save's (GFF4, by number).
pub trait Source {
    /// The value at a label as a read at `width` gives it ([`Value::Int`] for a whole number, [`Value::Text`],
    /// [`Value::Tlk`]); none where the struct has no such field.
    fn get(&self, label: Label, width: Width) -> Option<Value>;
}

/// A save's struct being written.
pub trait Sink {
    /// The value set at the label, at the field's own width in the struct; false, with nothing set, where the struct's
    /// template has no such field (the exe's `HasField`).
    fn set(&mut self, label: Label, width: Width, value: &Value) -> bool;
}

/// A field read alone by the class's own code: its template label and its save label, each with its width, as the
/// field's line declares them, and the field's Rust type `T`, which a read gives and a write takes.
pub struct Handle<T> {
    pub template: Option<(&'static str, Width)>,
    pub save: Option<(u32, Width)>,
    kind: std::marker::PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    /// A field a save holds at `label` and a template has none of.
    pub const fn saved(label: u32, width: Width) -> Self {
        Self::new(None, Some((label, width)))
    }

    /// A field a template holds by `name` and a save has none of.
    pub const fn template(name: &'static str, width: Width) -> Self {
        Self::new(Some((name, width)), None)
    }

    /// A field both hold: the template by `name`, the save at `label`.
    pub const fn both(name: &'static str, template: Width, label: u32, save: Width) -> Self {
        Self::new(Some((name, template)), Some((label, save)))
    }

    /// A field's handle from its line's labels.
    pub const fn new(template: Option<(&'static str, Width)>, save: Option<(u32, Width)>) -> Self {
        Self {
            template,
            save,
            kind: std::marker::PhantomData,
        }
    }
}

impl<T: FieldValue> Handle<T> {
    /// The field's value in a save's struct (the exe's `Get*`, the caller's `unwrap_or` its default); none where the
    /// field has no save label or the struct lacks it.
    pub fn read_save(&self, s: &dyn Source) -> Option<T> {
        let (label, width) = self.save?;
        T::from_value(&s.get(Label::Number(label), width)?)
    }

    /// The field's value in a template (the exe's `ReadField*`); none where the field has no template label or the
    /// template lacks it.
    pub fn read_template(&self, s: &dyn Source) -> Option<T> {
        let (label, width) = self.template?;
        T::from_value(&s.get(Label::Name(label), width)?)
    }

    /// The field's value set into a save's struct at its save label; false where it has none or the struct lacks it.
    pub fn write_save(&self, s: &mut dyn Sink, value: &T) -> bool {
        self.save
            .is_some_and(|(label, width)| s.set(Label::Number(label), width, &value.to_value()))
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

/// How a field is read and stored, by its kind: a getter and a store, each a plain function of the record.
pub enum Kind<R: 'static> {
    Flag(fn(&R) -> bool, fn(&mut R, bool)),
    Int(fn(&R) -> i32, fn(&mut R, i32)),
    Float(fn(&R) -> f32, fn(&mut R, f32)),
    Object(fn(&R) -> Option<u32>, fn(&mut R, Option<u32>)),
    MaybeInt(fn(&R) -> Option<i32>, fn(&mut R, Option<i32>)),
    MaybeFlag(fn(&R) -> Option<bool>, fn(&mut R, Option<bool>)),
    Text(fn(&R) -> String, fn(&mut R, String)),
    /// A talk-table string: its value, a store of one part by its name, and a store of it whole.
    Tlk(
        fn(&R) -> crate::world::state::object::TlkString,
        fn(&mut R, &str, Value) -> bool,
        fn(&mut R, crate::world::state::object::TlkString),
    ),
    /// A held record: the walkers over it.
    Record(Nested<R>),
}

/// The walkers over a record held inside another, each through the held record's own declaration.
pub struct Nested<R: 'static> {
    pub view: fn(&R) -> Vec<(&'static str, Value)>,
    pub set: fn(&mut R, &str, Value) -> bool,
    pub read_template: fn(&mut R, &dyn Source),
    pub read_save: fn(&mut R, &dyn Source),
    pub write_save: fn(&R, &mut dyn Sink),
}

/// One field of a record: its name (the struct's own), its kind, its labels and widths, and whether the class's load
/// hands it to a setter.
pub struct Field<R: 'static> {
    pub name: &'static str,
    pub kind: Kind<R>,
    pub template: Option<(&'static str, Width)>,
    pub save: Option<(u32, Width)>,
    pub setter: bool,
}

/// A record: a struct whose fields its [`record!`](crate::record) block declares.
pub trait Record: Sized + 'static {
    /// The record's fields, in the order of its declaration.
    const FIELDS: &'static [Field<Self>];
}

/// Every field of `r` with its value, in the declaration's order.
pub fn view<R: Record>(r: &R) -> Vec<(&'static str, Value)> {
    R::FIELDS.iter().map(|f| (f.name, value_of(r, f))).collect()
}

/// One field's value.
fn value_of<R: Record>(r: &R, f: &Field<R>) -> Value {
    match &f.kind {
        Kind::Flag(get, _) => Value::Flag(get(r)),
        Kind::Int(get, _) => Value::Int(get(r)),
        Kind::Float(get, _) => Value::Float(get(r)),
        Kind::Object(get, _) => Value::Object(get(r)),
        Kind::MaybeInt(get, _) => Value::MaybeInt(get(r)),
        Kind::MaybeFlag(get, _) => Value::MaybeFlag(get(r)),
        Kind::Text(get, _) => Value::Text(get(r)),
        Kind::Tlk(get, ..) => Value::Tlk(get(r)),
        Kind::Record(n) => Value::Record((n.view)(r)),
    }
}

/// One field stored with `value`: a value of its own kind as it is, an [`Value::Int`] as the word a list by name holds
/// (a flag where it is not 0, an object by its script id, an int set to it). False, with nothing stored, for a value
/// that does not fit it or a held record.
fn store<R: Record>(r: &mut R, f: &Field<R>, value: Value) -> bool {
    match (&f.kind, value) {
        (Kind::Flag(_, store), Value::Flag(b)) => store(r, b),
        (Kind::Flag(_, store), Value::Int(v)) => store(r, v != 0),
        (Kind::Int(_, store), Value::Int(v)) => store(r, v),
        (Kind::Float(_, store), Value::Float(v)) => store(r, v),
        (Kind::Object(_, store), Value::Object(o)) => store(r, o),
        (Kind::Object(_, store), Value::Int(v)) => store(r, object_from_script(v as u32)),
        (Kind::Text(_, store), Value::Text(t)) => store(r, t),
        (Kind::Tlk(.., store), Value::Tlk(t)) => store(r, t),
        (Kind::MaybeInt(_, store), Value::MaybeInt(v)) => store(r, v),
        (Kind::MaybeInt(_, store), Value::Int(v)) => store(r, Some(v)),
        (Kind::MaybeFlag(_, store), Value::MaybeFlag(v)) => store(r, v),
        (Kind::MaybeFlag(_, store), Value::Int(v)) => store(r, Some(v != 0)),
        _ => return false,
    }
    true
}

/// Which source a read walks.
#[derive(Clone, Copy)]
enum Side {
    Template,
    Save,
}

/// `r`'s fields read from a template: each with a template label asked of `s` at its width and stored where the
/// template has it; one it lacks is left as it stands, as the class's `ReadField*` with the current value as its
/// default leaves it. A setter's field is left to the class's code; a held record is read through its own declaration.
pub fn read_template<R: Record>(r: &mut R, s: &dyn Source) {
    read(r, s, Side::Template);
}

/// `r`'s fields read from a save's struct: each with a save label asked of `s` and stored where the struct has it, the
/// rest left as the template made them, as the class's `LoadFromStruct` leaves them (its `Get*` with the current value
/// as the default, and its `HasField` guards). A setter's field is left to the class's code.
pub fn read_save<R: Record>(r: &mut R, s: &dyn Source) {
    read(r, s, Side::Save);
}

fn read<R: Record>(r: &mut R, s: &dyn Source, side: Side) {
    for f in R::FIELDS {
        if let Kind::Record(n) = &f.kind {
            match side {
                Side::Template => (n.read_template)(r, s),
                Side::Save => (n.read_save)(r, s),
            }
            continue;
        }
        if f.setter {
            continue;
        }
        let asked = match side {
            Side::Template => f.template.map(|(name, width)| (Label::Name(name), width)),
            Side::Save => f.save.map(|(number, width)| (Label::Number(number), width)),
        };
        if let Some((label, width)) = asked
            && let Some(value) = s.get(label, width)
        {
            store(r, f, value);
        }
    }
}

/// `r`'s fields written into a save's struct: each with a save label, a setter's too, set at its width wherever the
/// struct's template has the label (the class's `SaveToStruct`, its `HasField` guards); a held record through its own
/// declaration.
pub fn write_save<R: Record>(r: &R, s: &mut dyn Sink) {
    for f in R::FIELDS {
        if let Kind::Record(n) = &f.kind {
            (n.write_save)(r, s);
        } else if let Some((label, width)) = f.save {
            s.set(Label::Number(label), width, &value_of(r, f));
        }
    }
}

/// The field of `r` at `path` (a name, or names joined by `.` through held records) stored with `value`. A value of the
/// field's own kind is stored as it is; an [`Value::Int`] is taken as the word a list by name holds (see
/// [`Value::word`]): a flag where it is not 0, an object by its script id, an int set to it. False, with nothing
/// stored, for a path that names no field or a value that does not fit it.
pub fn set<R: Record>(r: &mut R, path: &str, value: Value) -> bool {
    let (name, rest) = split_path(path);
    let Some(f) = R::FIELDS.iter().find(|f| f.name == name) else {
        return false;
    };
    match (&f.kind, rest) {
        (Kind::Record(n), Some(rest)) => (n.set)(r, rest, value),
        (Kind::Tlk(_, part, _), Some(rest)) => part(r, rest, value),
        (_, Some(_)) | (Kind::Record(..) | Kind::Tlk(..), None) => false,
        (_, None) => store(r, f, value),
    }
}

/// A path's first name and the rest after its first `.`, none where it names one field.
fn split_path(path: &str) -> (&str, Option<&str>) {
    path.split_once('.')
        .map_or((path, None), |(name, rest)| (name, Some(rest)))
}

/// The value of the field of `r` at `path`, as [`set`] names it; none for a path that names no field.
pub fn get<R: Record>(r: &R, path: &str) -> Option<Value> {
    let (name, rest) = split_path(path);
    let field = R::FIELDS.iter().find(|f| f.name == name)?;
    // Materialize only the requested field; the public nested view remains unchanged.
    get_value(value_of(r, field), rest)
}

/// [`get`] within a record's view.
fn get_in(fields: Vec<(&'static str, Value)>, path: &str) -> Option<Value> {
    let (name, rest) = split_path(path);
    let (_, value) = fields.into_iter().find(|(n, _)| *n == name)?;
    get_value(value, rest)
}

/// A materialized field's value, moved out without cloning a nested record again.
fn get_value(value: Value, rest: Option<&str>) -> Option<Value> {
    match (rest, value) {
        (None, value) => Some(value),
        (Some(rest), Value::Record(inner)) => get_in(inner, rest),
        (Some(part), Value::Tlk(t)) => t.get(part),
        (Some(_), _) => None,
    }
}

/// A record's declaration: `record! { Name { field: Kind, template "Label" Width, save LABEL Width, setter HANDLE; ...
/// } }`, a line a field, each part after the kind left out where the field has none. The kind is one of `Flag`, `Int`,
/// `Float`, `Object`, `MaybeInt`, `MaybeFlag`, `Text`, `Tlk` (a talk-table string) or `Record` (a held record that has
/// its own block); a `save` label is a constant of [`crate::save::labels`] by its name; a width is a
/// [`Width`](crate::world::state::record::Width). It makes the record's [`Record::FIELDS`] and a
/// [`Handle`](crate::world::state::record::Handle) constant for each `setter`.
#[macro_export]
macro_rules! record {
    ($name:ident { $(
        $field:ident : $kind:ident
        $(, template $tl:literal $tw:ident)?
        $(, save $sl:ident $sw:ident)?
        $(, setter $h:ident)?
    ;)* }) => {
        impl $crate::world::state::record::Record for $name {
            const FIELDS: &'static [$crate::world::state::record::Field<Self>] = &[
                $($crate::world::state::record::Field {
                    name: stringify!($field),
                    kind: $crate::record!(@kind $name, $field, $kind),
                    template: $crate::record!(@template $($tl $tw)?),
                    save: $crate::record!(@save $($sl $sw)?),
                    setter: $crate::record!(@setter $($h)?),
                },)*
            ];
        }
        impl $name {
            $($crate::record!(@handle [$($h)?] $kind [$($tl $tw)?] [$($sl $sw)?]);)*
        }
    };
    (@template) => { None };
    (@template $tl:literal $tw:ident) => { Some(($tl, $crate::world::state::record::Width::$tw)) };
    (@save) => { None };
    (@save $sl:ident $sw:ident) => {
        Some(($crate::save::labels::$sl, $crate::world::state::record::Width::$sw))
    };
    (@setter) => { false };
    (@setter $h:ident) => { true };
    (@handle [] $kind:ident [$($t:tt)*] [$($s:tt)*]) => {};
    (@handle [$h:ident] $kind:ident [$($t:tt)*] [$($s:tt)*]) => {
        /// The field's handle, for the class's code that reads it alone.
        pub const $h: $crate::world::state::record::Handle<$crate::record!(@type $kind)> =
            $crate::world::state::record::Handle::new($crate::record!(@template $($t)*), $crate::record!(@save $($s)*));
    };
    (@type Flag) => { bool };
    (@type Int) => { i32 };
    (@type Float) => { f32 };
    (@type Object) => { Option<u32> };
    (@type Text) => { String };
    (@type Tlk) => { $crate::world::state::object::TlkString };
    (@kind $name:ident, $field:ident, Flag) => {
        $crate::world::state::record::Kind::Flag(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Int) => {
        $crate::world::state::record::Kind::Int(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Float) => {
        $crate::world::state::record::Kind::Float(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Object) => {
        $crate::world::state::record::Kind::Object(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, MaybeInt) => {
        $crate::world::state::record::Kind::MaybeInt(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, MaybeFlag) => {
        $crate::world::state::record::Kind::MaybeFlag(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Text) => {
        $crate::world::state::record::Kind::Text(|r: &$name| r.$field.clone(), |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Tlk) => {
        $crate::world::state::record::Kind::Tlk(
            |r: &$name| r.$field.clone(),
            |r: &mut $name, part, v| r.$field.set(part, v),
            |r: &mut $name, v| r.$field = v,
        )
    };
    (@kind $name:ident, $field:ident, Record) => {
        $crate::world::state::record::Kind::Record($crate::world::state::record::Nested {
            view: |r: &$name| $crate::world::state::record::view(&r.$field),
            set: |r: &mut $name, path, v| $crate::world::state::record::set(&mut r.$field, path, v),
            read_template: |r: &mut $name, s| $crate::world::state::record::read_template(&mut r.$field, s),
            read_save: |r: &mut $name, s| $crate::world::state::record::read_save(&mut r.$field, s),
            write_save: |r: &$name, s| $crate::world::state::record::write_save(&r.$field, s),
        })
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::value::OBJECT_INVALID;

    /// A held record of the tests' own.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Inner {
        name_set: bool,
    }
    crate::record! { Inner {
        name_set: Flag;
    } }

    /// A record with one field of each kind.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Outer {
        flag: bool,
        int: i32,
        object: Option<u32>,
        maybe: Option<i32>,
        inner: Inner,
        name: crate::world::state::object::TlkString,
    }
    crate::record! { Outer {
        flag: Flag;
        int: Int;
        object: Object;
        maybe: MaybeInt;
        inner: Record;
        name: Tlk;
    } }

    /// When a record is viewed, the walker shall give every declared field by its name with its value, in the
    /// declaration's order, a held record as its own named list.
    #[test]
    fn a_view_gives_each_field_by_its_name_in_order() {
        let r = Outer {
            flag: true,
            int: 7,
            object: Some(3),
            maybe: None,
            inner: Inner { name_set: true },
            name: Default::default(),
        };
        assert_eq!(
            view(&r),
            [
                ("flag", Value::Flag(true)),
                ("int", Value::Int(7)),
                ("object", Value::Object(Some(3))),
                ("maybe", Value::MaybeInt(None)),
                ("inner", Value::Record(vec![("name_set", Value::Flag(true))])),
                ("name", Value::Tlk(Default::default())),
            ]
        );
    }

    /// When a field is set by its path, the walker shall store a value of its kind as it is and an int word as a list
    /// by name holds it, and shall store nothing for a path that names no field or a value that does not fit it.
    #[test]
    fn a_set_by_path_stores_a_value_or_a_word() {
        struct Case {
            name: &'static str,
            path: &'static str,
            value: Value,
            stored: bool,
            after: Outer,
        }
        let base = Outer::default;
        let cases = [
            Case {
                name: "a flag",
                path: "flag",
                value: Value::Flag(true),
                stored: true,
                after: Outer { flag: true, ..base() },
            },
            Case {
                name: "a flag's word 2",
                path: "flag",
                value: Value::Int(2),
                stored: true,
                after: Outer { flag: true, ..base() },
            },
            Case {
                name: "an int",
                path: "int",
                value: Value::Int(-4),
                stored: true,
                after: Outer { int: -4, ..base() },
            },
            Case {
                name: "an object",
                path: "object",
                value: Value::Int(9),
                stored: true,
                after: Outer {
                    object: Some(9),
                    ..base()
                },
            },
            Case {
                name: "an object's OBJECT_INVALID is none",
                path: "object",
                value: Value::Int(OBJECT_INVALID as i32),
                stored: true,
                after: base(),
            },
            Case {
                name: "an int set",
                path: "maybe",
                value: Value::Int(0),
                stored: true,
                after: Outer {
                    maybe: Some(0),
                    ..base()
                },
            },
            Case {
                name: "a held record's field",
                path: "inner.name_set",
                value: Value::Int(1),
                stored: true,
                after: Outer {
                    inner: Inner { name_set: true },
                    ..base()
                },
            },
            Case {
                name: "no such field",
                path: "nothing",
                value: Value::Int(1),
                stored: false,
                after: base(),
            },
            Case {
                name: "a held record whole",
                path: "inner",
                value: Value::Int(1),
                stored: false,
                after: base(),
            },
            Case {
                name: "a path through a flag",
                path: "flag.x",
                value: Value::Int(1),
                stored: false,
                after: base(),
            },
            Case {
                name: "a flag for an int",
                path: "int",
                value: Value::Flag(true),
                stored: false,
                after: base(),
            },
        ];
        for c in cases {
            let mut r = base();
            assert_eq!(set(&mut r, c.path, c.value), c.stored, "{}", c.name);
            assert_eq!(r, c.after, "{}", c.name);
        }
    }

    /// When a field is asked by its path, the walker shall answer its value, a held record's field through the record,
    /// and none for a path that names no field.
    #[test]
    fn a_get_by_path_answers_the_fields_value() {
        let r = Outer {
            int: 5,
            inner: Inner { name_set: true },
            ..Outer::default()
        };
        assert_eq!(get(&r, "int"), Some(Value::Int(5)));
        assert_eq!(get(&r, "inner.name_set"), Some(Value::Flag(true)));
        assert_eq!(get(&r, "inner.other"), None);
        assert_eq!(get(&r, "int.x"), None);
        assert_eq!(get(&r, "missing"), None);
        assert_eq!(get(&r, ""), None);
        assert_eq!(get(&r, "inner."), None);
        assert_eq!(get(&r, "inner.name_set.x"), None);
        assert_eq!(get(&r, "inner"), Some(Value::Record(view(&r.inner))));
        assert_eq!(get(&r, "name"), Some(Value::Tlk(r.name.clone())));
    }

    /// When a talk-table string's strref is set by its path, the walker shall store it as the string's strref, leaving
    /// its text, and answer it by the same path; its text has no word a list holds.
    #[test]
    fn a_talk_table_strings_strref_is_set_and_got_by_its_part() {
        let mut r = Outer::default();
        r.name.text = Some("Given".into());
        assert!(set(&mut r, "name.strref", Value::Int(1234)));
        assert_eq!(r.name.strref, Some(1234));
        assert_eq!(r.name.text.as_deref(), Some("Given"));
        assert_eq!(get(&r, "name.strref"), Some(Value::MaybeInt(Some(1234))));
        assert!(!set(&mut r, "name.text", Value::Int(1)));
        assert_eq!(get(&r, "name.text"), None);
    }

    /// A value's word is what a list by name holds: a flag 1 or 0, an object's script id, an int not set none.
    #[test]
    fn a_values_word_is_a_lists_int() {
        assert_eq!(Value::Flag(true).word(), Some(1));
        assert_eq!(Value::Object(None).word(), None);
        assert_eq!(Value::Object(Some(4)).word(), Some(4));
        assert_eq!(Value::MaybeInt(None).word(), None);
        assert_eq!(Value::Record(Vec::new()).word(), None);
    }

    /// A held record with a save label of the tests' own.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Deep {
        checks: i32,
    }
    crate::record! { Deep {
        checks: Int, template "TrapDetection" I32, save OBJECT_DC_DETECT_CHECK I32;
    } }

    /// A record whose lines name labels: one on both sides, one on the template's alone, one a setter takes, a text, an
    /// object, a held record and a field with none.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Labelled {
        lock: i32,
        required: bool,
        health: i32,
        key: String,
        corpse: Option<u32>,
        deep: Deep,
        unsaved: i32,
    }
    crate::record! { Labelled {
        lock: Int, template "PickLock" I32, save OBJECT_PICK_LOCK I32;
        required: Flag, template "KeyRequired" U8;
        health: Int, template "Health" I16, save OBJECT_HEALTH I32, setter HEALTH;
        key: Text, template "KeyName" Text;
        corpse: Object, save LOOTABLE_OBJECT_ID U32;
        deep: Record;
        unsaved: Int;
    } }

    use crate::save::labels::{LOOTABLE_OBJECT_ID, OBJECT_DC_DETECT_CHECK, OBJECT_HEALTH, OBJECT_PICK_LOCK};
    use crate::test_support::Fields;

    /// Every field as a test sets it before a read.
    fn before() -> Labelled {
        Labelled {
            lock: 10,
            required: false,
            health: 5,
            key: "old".into(),
            corpse: Some(3),
            deep: Deep { checks: 1 },
            unsaved: 7,
        }
    }

    /// When a template is read into a record, the walker shall store each field the template has by its template label
    /// (a held record's through its own declaration), shall leave a field the template lacks, a field with no template
    /// label and a setter's field as they stand. [CCPlaceable::ReadFields 0x00750370: ReadFieldINT 0x00A37050 with the
    /// current value as its default]
    #[test]
    fn a_template_read_stores_what_the_template_has() {
        let template = Fields::of([
            (Label::Name("PickLock"), Value::Int(40)),
            (Label::Name("KeyName"), Value::Text("key".into())),
            (Label::Name("Health"), Value::Int(9)),
            (Label::Name("TrapDetection"), Value::Int(12)),
        ]);
        let mut r = before();
        read_template(&mut r, &template);
        assert_eq!(
            r,
            Labelled {
                lock: 40,
                key: "key".into(),
                deep: Deep { checks: 12 },
                ..before()
            }
        );
        assert!(
            !template.asked.borrow().contains(&Label::Name("Health")),
            "a setter's field is the class's to read"
        );
    }

    /// When a save's struct is read into a record, the walker shall store each field the struct has by its save label,
    /// an object as its id or none for OBJECT_INVALID, and leave the rest as the template made them. [CCPlaceable::
    /// LoadFromStruct 0x0074FE30: HasField, then Get* with the current value as the default]
    #[test]
    fn a_save_read_stores_what_the_struct_has() {
        let save = Fields::of([
            (Label::Number(OBJECT_PICK_LOCK), Value::Int(25)),
            (Label::Number(LOOTABLE_OBJECT_ID), Value::Int(OBJECT_INVALID as i32)),
            (Label::Number(OBJECT_HEALTH), Value::Int(0)),
        ]);
        let mut r = before();
        read_save(&mut r, &save);
        assert_eq!(
            r,
            Labelled {
                lock: 25,
                corpse: None,
                ..before()
            }
        );
        assert_eq!(
            Labelled::HEALTH.read_save(&save),
            Some(0),
            "the setter's handle reads it"
        );
    }

    /// When a record is written into a save's struct, the walker shall set every field with a save label at its width,
    /// a setter's and a held record's too, wherever the struct's template has the label, and nothing else.
    /// [CCPlaceable::SaveToStruct 0x0074D600: HasField 0x004D9F90 before each guarded Set*]
    #[test]
    fn a_save_write_sets_every_saved_field_the_template_has() {
        let mut save = Fields::template(&[OBJECT_PICK_LOCK, OBJECT_HEALTH, OBJECT_DC_DETECT_CHECK]);
        write_save(&before(), &mut save);
        assert_eq!(
            save.set,
            [
                (Label::Number(OBJECT_PICK_LOCK), Width::I32),
                (Label::Number(OBJECT_HEALTH), Width::I32),
                (Label::Number(OBJECT_DC_DETECT_CHECK), Width::I32),
            ],
            "the corpse's label is not in the struct's template"
        );
        assert_eq!(save.values[&Label::Number(OBJECT_HEALTH)], Some(Value::Int(5)));
        assert_eq!(save.values[&Label::Number(OBJECT_DC_DETECT_CHECK)], Some(Value::Int(1)));
    }

    /// A whole number read at a width keeps its low bits, signed as the width is. [ReadFieldSHORT 0x00A36F70: MOVSX;
    /// GetUInt8: one byte]
    #[test]
    fn a_width_narrows_a_whole_number() {
        assert_eq!(Width::U8.narrow(0x1FF), 0xFF);
        assert_eq!(Width::I16.narrow(0xFFFF), -1);
        assert_eq!(Width::U16.narrow(-1), 0xFFFF);
        assert_eq!(Width::U32.narrow(0xFFFF_FFFF), -1);
    }
}
