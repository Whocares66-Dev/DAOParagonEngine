//! A record's declaration: the fields of one exe class that change and are read together, named once beside their
//! struct, so that what reads or writes a record by name walks the declaration and names no field itself.
//!
//! A record is a struct of typed fields with the class constructor's values as its `Default` (each field's doc gives its
//! offset and that value). Beside it, one [`record!`](crate::record) block lists its fields, a line a field: its name and
//! its kind. The block makes the record's [`Record::FIELDS`], and two walkers read them:
//! - [`view`]: every field's value by its name, a held record's as a nested list, as the remote control prints an object;
//! - [`set`]: one field stored by its dotted path (`"key.name"`), as the remote control's setter and the lists that still
//!   name an object's fields by a string (a template's, an area instance's, a save's) store one.
//!
//! A store through [`set`] is a plain store. Where the exe writes a field through a setter that does more (`SetImmortal`,
//! `SetIsStatue`), that setter is the rule's, and a caller that wants it runs it.
//!
//! The kinds are the fields' Rust types as the exe types them: [`Value::Flag`] a byte flag (`bool`), [`Value::Int`] an
//! int (`i32`), [`Value::Object`] an object reference (`Option<u32>`, none for OBJECT_INVALID), [`Value::MaybeInt`] an int
//! with the flag that says it is set (`Option<i32>`), [`Value::MaybeFlag`] a flag that may be unset (`Option<bool>`),
//! [`Value::Text`] a text (`String`), [`Value::Tlk`] a talk-table string (the exe's `LocString`),
//! [`Value::Record`] a record held inside this one.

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
    /// A held record's fields, each by its name.
    Record(Vec<(&'static str, Value)>),
}

impl Value {
    /// The value as the int word a list that names fields by a string holds it (a template's, an instance's, a save's):
    /// a flag 1 or 0, an object its id; no object and an int not set have none, as such a list leaves them out. A held
    /// record has none.
    pub fn word(&self) -> Option<i32> {
        match *self {
            Value::Flag(b) => Some(i32::from(b)),
            Value::Int(v) => Some(v),
            Value::Object(o) => o.map(|id| id as i32),
            Value::MaybeInt(v) => v,
            Value::MaybeFlag(v) => v.map(i32::from),
            Value::Text(_) | Value::Tlk(_) | Value::Record(_) => None,
        }
    }
}

/// How a field is read and stored, by its kind: a getter and a store, each a plain function of the record.
pub enum Kind<R: 'static> {
    Flag(fn(&R) -> bool, fn(&mut R, bool)),
    Int(fn(&R) -> i32, fn(&mut R, i32)),
    Object(fn(&R) -> Option<u32>, fn(&mut R, Option<u32>)),
    MaybeInt(fn(&R) -> Option<i32>, fn(&mut R, Option<i32>)),
    MaybeFlag(fn(&R) -> Option<bool>, fn(&mut R, Option<bool>)),
    Text(fn(&R) -> String, fn(&mut R, String)),
    /// A talk-table string: its value, and a store of one part by its name.
    Tlk(
        fn(&R) -> crate::world::state::object::TlkString,
        fn(&mut R, &str, Value) -> bool,
    ),
    /// A held record: its view, and a store by the path within it.
    Record(fn(&R) -> Vec<(&'static str, Value)>, fn(&mut R, &str, Value) -> bool),
}

/// One field of a record: its name (the struct's own) and its kind.
pub struct Field<R: 'static> {
    pub name: &'static str,
    pub kind: Kind<R>,
}

/// A record: a struct whose fields its [`record!`](crate::record) block declares.
pub trait Record: Sized + 'static {
    /// The record's fields, in the order of its declaration.
    const FIELDS: &'static [Field<Self>];
}

/// Every field of `r` with its value, in the declaration's order.
pub fn view<R: Record>(r: &R) -> Vec<(&'static str, Value)> {
    R::FIELDS
        .iter()
        .map(|f| {
            let v = match &f.kind {
                Kind::Flag(get, _) => Value::Flag(get(r)),
                Kind::Int(get, _) => Value::Int(get(r)),
                Kind::Object(get, _) => Value::Object(get(r)),
                Kind::MaybeInt(get, _) => Value::MaybeInt(get(r)),
                Kind::MaybeFlag(get, _) => Value::MaybeFlag(get(r)),
                Kind::Text(get, _) => Value::Text(get(r)),
                Kind::Tlk(get, _) => Value::Tlk(get(r)),
                Kind::Record(get, _) => Value::Record(get(r)),
            };
            (f.name, v)
        })
        .collect()
}

/// The field of `r` at `path` (a name, or names joined by `.` through held records) stored with `value`. A value of the
/// field's own kind is stored as it is; an [`Value::Int`] is taken as the word a list by name holds (see [`Value::word`]):
/// a flag where it is not 0, an object by its script id, an int set to it. False, with nothing stored, for a path that
/// names no field or a value that does not fit it.
pub fn set<R: Record>(r: &mut R, path: &str, value: Value) -> bool {
    let (name, rest) = match path.split_once('.') {
        Some((name, rest)) => (name, Some(rest)),
        None => (path, None),
    };
    let Some(f) = R::FIELDS.iter().find(|f| f.name == name) else {
        return false;
    };
    match (&f.kind, rest, value) {
        (Kind::Record(_, store), Some(rest), value) | (Kind::Tlk(_, store), Some(rest), value) => store(r, rest, value),
        (_, Some(_), _) | (Kind::Record(..) | Kind::Tlk(..), None, _) => false,
        (Kind::Flag(_, store), None, Value::Flag(b)) => {
            store(r, b);
            true
        }
        (Kind::Flag(_, store), None, Value::Int(v)) => {
            store(r, v != 0);
            true
        }
        (Kind::Int(_, store), None, Value::Int(v)) => {
            store(r, v);
            true
        }
        (Kind::Object(_, store), None, Value::Object(o)) => {
            store(r, o);
            true
        }
        (Kind::Object(_, store), None, Value::Int(v)) => {
            store(r, object_from_script(v as u32));
            true
        }
        (Kind::Text(_, store), None, Value::Text(t)) => {
            store(r, t);
            true
        }
        (Kind::MaybeInt(_, store), None, Value::MaybeInt(v)) => {
            store(r, v);
            true
        }
        (Kind::MaybeInt(_, store), None, Value::Int(v)) => {
            store(r, Some(v));
            true
        }
        (Kind::MaybeFlag(_, store), None, Value::MaybeFlag(v)) => {
            store(r, v);
            true
        }
        (Kind::MaybeFlag(_, store), None, Value::Int(v)) => {
            store(r, Some(v != 0));
            true
        }
        _ => false,
    }
}

/// The value of the field of `r` at `path`, as [`set`] names it; none for a path that names no field.
pub fn get<R: Record>(r: &R, path: &str) -> Option<Value> {
    let (name, rest) = match path.split_once('.') {
        Some((name, rest)) => (name, Some(rest)),
        None => (path, None),
    };
    let (_, value) = view(r).into_iter().find(|(n, _)| *n == name)?;
    match (rest, value) {
        (None, value) => Some(value),
        (Some(rest), Value::Record(fields)) => get_in(&fields, rest),
        (Some(part), Value::Tlk(t)) => t.get(part),
        (Some(_), _) => None,
    }
}

/// [`get`] within a held record's view.
fn get_in(fields: &[(&'static str, Value)], path: &str) -> Option<Value> {
    let (name, rest) = match path.split_once('.') {
        Some((name, rest)) => (name, Some(rest)),
        None => (path, None),
    };
    let (_, value) = fields.iter().find(|(n, _)| *n == name)?;
    match (rest, value) {
        (None, value) => Some(value.clone()),
        (Some(rest), Value::Record(inner)) => get_in(inner, rest),
        (Some(part), Value::Tlk(t)) => t.get(part),
        (Some(_), _) => None,
    }
}

/// A record's declaration: `record! { Name { field: Kind; ... } }`, a line a field, its kind one of `Flag`, `Int`,
/// `Object`, `MaybeInt`, `MaybeFlag`, `Text`, `Tlk` (a talk-table string) or `Record` (a held record that has its own block). It makes the record's [`Record::FIELDS`].
#[macro_export]
macro_rules! record {
    ($name:ident { $($field:ident : $kind:ident;)* }) => {
        impl $crate::world::state::record::Record for $name {
            const FIELDS: &'static [$crate::world::state::record::Field<Self>] = &[
                $($crate::world::state::record::Field {
                    name: stringify!($field),
                    kind: $crate::record!(@kind $name, $field, $kind),
                },)*
            ];
        }
    };
    (@kind $name:ident, $field:ident, Flag) => {
        $crate::world::state::record::Kind::Flag(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Int) => {
        $crate::world::state::record::Kind::Int(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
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
        )
    };
    (@kind $name:ident, $field:ident, Record) => {
        $crate::world::state::record::Kind::Record(
            |r: &$name| $crate::world::state::record::view(&r.$field),
            |r: &mut $name, path, v| $crate::world::state::record::set(&mut r.$field, path, v),
        )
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

    /// When a field is set by its path, the walker shall store a value of its kind as it is and an int word as a list by
    /// name holds it, and shall store nothing for a path that names no field or a value that does not fit it.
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
    }

    /// When a talk-table string's strref is set by its path, the walker shall store it as the string's strref, leaving its
    /// text, and answer it by the same path; its text has no word a list holds.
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
}
