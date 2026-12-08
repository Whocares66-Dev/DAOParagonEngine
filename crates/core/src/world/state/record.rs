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

mod declaration;
mod io;
mod value;

use crate::scripting::value::object_from_script;
pub use declaration::{Field, Kind, Nested, Record};
pub use io::{Handle, Label, Sink, Source, Width, read_save, read_template, write_save};
pub use value::{FieldValue, Value};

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
    match (&field.kind, rest) {
        (Kind::Record(nested), Some(rest)) => get_in((nested.view)(r), rest),
        (Kind::Tlk(get, ..), Some(part)) => get(r).get(part),
        (_, Some(_)) => None,
        (_, None) => Some(value_of(r, field)),
    }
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

#[cfg(test)]
mod tests;
