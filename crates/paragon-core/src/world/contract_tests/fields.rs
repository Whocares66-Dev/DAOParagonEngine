//! An object's own fields as scripts and the engine read them: the area it names, its name's string reference, its
//! group.

use super::*;
use crate::scripting::value::OBJECT_INVALID;

#[derive(Debug)]
struct Names {
    name: &'static str,
    /// What the object's area id names, made by the row.
    names: fn(&mut World, u32) -> u32,
}

/// When a script asks GetArea(o) of a placed object, the object shall immediately push o's area id as it holds it,
/// whatever that id names now. [`GETAREA` 0x00655000 (`GetAreaOrAttackTarget` with 0xDF): +0x254 pushed unchecked]
#[test]
fn get_area_answers_the_objects_area_id_as_held() {
    #[rustfmt::skip]
    let rows = [
        Names { name: "its area", names: |w, _| area(w, "b") },
        Names { name: "no id", names: |_, _| OBJECT_INVALID },
        Names { name: "an object destroyed", names: |w, a| gone(w, a) },
        Names { name: "a placeable", names: |w, a| object(w, a, ObjectType::Placeable, "p", Vec3::ZERO) },
    ];
    for row in rows {
        let (mut w, a) = world();
        let c = object(&mut w, a, ObjectType::Creature, "c", Vec3::ZERO);
        let named = (row.names)(&mut w, a);
        w.put_in_area(c, named);
        assert_eq!(get_area(&mut w, c), Value::Object(named), "{}", row.name);
    }
}

/// When a script asks GetArea of a world map or a pin, the object shall immediately answer OBJECT_INVALID, though
/// either is held in an area. [`GETAREA` 0x00655000: `CClientExoApp::GetObjectById` 0x005D5BE0 null for them, -1
/// pushed]
#[test]
fn get_area_of_a_map_or_a_pin_is_no_area() {
    let (mut w, a) = world();
    for kind in [ObjectType::Map, ObjectType::MapPatch] {
        let o = object(&mut w, a, kind, "m", Vec3::ZERO);
        assert_eq!(get_area(&mut w, o), Value::Object(OBJECT_INVALID), "{kind:?}");
    }
    let p = object(&mut w, a, ObjectType::Placeable, "p", Vec3::ZERO);
    assert_eq!(get_area(&mut w, p), Value::Object(a));
}

#[derive(Debug)]
struct Strref {
    name: &'static str,
    kind: ObjectType,
    set: Option<i32>,
    answer: i32,
}

/// When a script asks GetNameStrRef(o), the object shall immediately push the string reference SetLocName gave o's
/// name, -1 for none given, and 0 for an id of no object. [`GETNAMESTRREF` 0x00669370: 0x006693A6..0x006693B1, the `JZ`
/// at 0x006693A4; `SETLOCNAME` 0x00664440]
#[test]
fn get_name_strref_answers_the_reference_set_loc_name_gave() {
    #[rustfmt::skip]
    let rows = [
        Strref { name: "a creature", kind: ObjectType::Creature, set: Some(1234), answer: 1234 },
        Strref { name: "a placeable", kind: ObjectType::Placeable, set: Some(7), answer: 7 },
        Strref { name: "a waypoint", kind: ObjectType::Waypoint, set: Some(0), answer: 0 },
        Strref { name: "an item", kind: ObjectType::Item, set: Some(-5), answer: -5 },
        Strref { name: "a creature never named", kind: ObjectType::Creature, set: None, answer: -1 },
    ];
    for row in rows {
        let (mut w, a) = world();
        let o = object(&mut w, a, row.kind, "o", Vec3::ZERO);
        if let Some(strref) = row.set {
            set_loc_name(&mut w, o, strref);
        }
        let stack = get_name_strref(&mut w, Value::Object(o)).expect("the command runs");
        assert_eq!(stack, [Value::Int(5), Value::Int(row.answer)], "{}", row.name);
        let again = get_name_strref(&mut w, Value::Object(o)).expect("the command runs");
        assert_eq!(again, stack, "{}: a read changes nothing", row.name);
    }
    let (mut w, a) = world();
    let (module, party) = (w.module(), w.party());
    for o in [OBJECT_INVALID, 0x7FFF_0000, a, module, party] {
        assert_eq!(
            get_name_strref(&mut w, Value::Object(o)),
            Ok(vec![Value::Int(5), Value::Int(0)]),
            "{o:#x}"
        );
    }
}

/// If GetNameStrRef's cell is no object, then the object shall immediately fail the script. [`GETNAMESTRREF`
/// 0x00669370: `StackPopObject`'s `JNZ` at 0x00669386 not taken, -639 at 0x00669388]
#[test]
fn get_name_strref_of_a_cell_that_is_no_object_fails_the_script() {
    let (mut w, _) = world();
    for cell in [Value::Int(3), text("x")] {
        assert!(get_name_strref(&mut w, cell.clone()).is_err(), "{cell:?}");
    }
}

/// When an object is made with no GroupId of its own, the object shall hold group -1, so it is hostile to no group and
/// no group to it. [`CCObject::CCObject` 0x00699670 +0x3C0, kept where `CCObject::ReadFields` 0x0069AAD0 finds no
/// GroupId]
#[test]
fn an_object_without_a_group_is_of_group_minus_one() {
    let (mut w, a) = world();
    let item = object(&mut w, a, ObjectType::Item, "i", Vec3::ZERO);
    let loner = object(&mut w, a, ObjectType::Creature, "l", Vec3::ZERO);
    let foe = object(&mut w, a, ObjectType::Creature, "f", Vec3::new(1.0, 0.0, 0.0));
    in_group(&mut w, foe, 1);
    assert_eq!((group_of(&w, item), group_of(&w, loner)), (-1, -1));
    assert!(!hostile(&w, loner, foe) && !hostile(&w, foe, loner));
    assert!(!hostile_to_group(&w, 1, loner));
}

/// When a script asks SetName(o, name), the object shall immediately give o that name, so GetName(o) answers it.
/// [`SETNAME` 0x0066BA00, `GETNAME` 0x0066BBA0]
#[test]
fn a_name_set_is_the_name_get_name_answers() {
    use crate::scripting::commands::names::{GET_NAME, SET_NAME};
    let (mut w, a) = world();
    let dog = creature(&mut w, a, "dog", Vec3::ZERO);
    call(&mut w, dog, SET_NAME, &[Value::Object(dog), text("Hound")]);
    assert_eq!(call(&mut w, dog, GET_NAME, &[Value::Object(dog)]), [text("Hound")]);
}
