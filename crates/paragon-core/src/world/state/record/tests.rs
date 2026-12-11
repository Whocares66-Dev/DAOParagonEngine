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
            name: "an object's 0 is none",
            path: "object",
            value: Value::Int(0),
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
