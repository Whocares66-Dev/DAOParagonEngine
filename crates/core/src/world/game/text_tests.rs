use super::script_test_support::resource;
use super::script_test_support::script_run;
use super::script_test_support::text;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_NAME;
use crate::scripting::commands::names::GET_TLK_TABLE_STRING;
use crate::scripting::commands::names::IS_STRING_EMPTY;
use crate::scripting::commands::names::TO_STRING;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// ToString(v) as the hero's script calls it: the stack it leaves.
fn to_string(w: &mut World, v: Value) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, TO_STRING, &[v])
}

/// ToString (TO_STRING) of a float, as a script gets it: the text `ForScript_FloatToString` 0x004C2B80 makes.
fn float_to_string(f: f32) -> String {
    match to_string(&mut World::default(), Value::Float(f)).as_slice() {
        [Value::String(s)] => s.to_string(),
        stack => panic!("ToString left {stack:?}"),
    }
}

/// 0x004C2B80 (called by TOSTRING at 0x00668FFF) formats the float, widened to a double, with "%f" (0x00AF02D4): no
/// padding, a '-' only when negative, the integer part, '.', and exactly six decimals rounded from the value.
#[test]
fn float_to_string_0x004c2b80_writes_percent_f_with_six_decimals() {
    assert_eq!(float_to_string(1.5), "1.500000");
    assert_eq!(float_to_string(-2.25), "-2.250000");
    assert_eq!(float_to_string(0.0), "0.000000");
    assert_eq!(float_to_string(3.0), "3.000000");
    // 0.1 as a float is 0.100000001490116...: six decimals hide the error.
    assert_eq!(float_to_string(0.1), "0.100000");
    // 1234.5678 as a float is 1234.5677490234375: rounded at the sixth decimal.
    assert_eq!(float_to_string(1234.5678), "1234.567749");
    // Below half a millionth: all zeros, the sign kept.
    assert_eq!(float_to_string(1e-7), "0.000000");
    assert_eq!(float_to_string(-1e-7), "-0.000000");
}

/// 0x004C2B80's buffer count is 31 units (EDX = 0x1F at 0x004C2BA3): text of 31 units or more is cut to its first
/// 30, the CRT terminating it in the last slot (0x008E78D8), with no failure. The head is the value's digits.
#[test]
fn float_to_string_0x004c2b80_cuts_text_past_thirty_units_to_thirty() {
    // 1e30 as a float is 1000000015047466219876688855040: 31 integer digits, then ".000000".
    let s = float_to_string(1e30);
    assert_eq!(s.chars().count(), 30, "{s}");
    assert!(s.starts_with("10000000150474662"), "{s}");
    assert!(!s.contains('.'), "{s}");
    let s = float_to_string(-1e30);
    assert_eq!(s.chars().count(), 30, "{s}");
    assert!(s.starts_with("-10000000150474662"), "{s}");
    // 1e23 as a float is 99999997781963083612160 (23 digits): with its '-' and ".000000" 31 units, the last decimal
    // cut.
    let s = float_to_string(-1e23);
    assert_eq!(s.chars().count(), 30, "{s}");
    assert!(s.starts_with("-9999999778196308"), "{s}");
    assert!(s.ends_with(".00000"), "{s}");
}

/// 0x004C2B80: text of 30 units or fewer fits with its terminator (0x008E7891 to 0x008E78B9) and is given whole.
#[test]
fn float_to_string_0x004c2b80_keeps_text_of_thirty_units_or_fewer_whole() {
    assert_eq!(float_to_string(12345678.0), "12345678.000000");
    assert_eq!(float_to_string(-16777216.0), "-16777216.000000");
    // 1e22 as a float is 9999999778196308361216 (22 digits): 29 units in all.
    let s = float_to_string(1e22);
    assert_eq!(s.chars().count(), 29, "{s}");
    assert!(s.starts_with("9999999778196308"), "{s}");
    assert!(s.ends_with(".000000"), "{s}");
    // 1e23 as a float, 23 digits: exactly 30 units, kept whole.
    let s = float_to_string(1e23);
    assert_eq!(s.chars().count(), 30, "{s}");
    assert!(s.starts_with("9999999778196308"), "{s}");
    assert!(s.ends_with(".000000"), "{s}");
}

/// A talk table holding two strings: 42 "Ostagar" and 43 "Lothering"; no other id.
fn two_strings() -> crate::test_support::Strings {
    crate::test_support::Strings::default()
        .string(42, "Ostagar")
        .string(43, "Lothering")
}

/// A script that pushes 7, then `cells` (the last pushed is the first popped), then calls GetTlkTableString with
/// [`two_strings`] as the talk table: whether the run ended without an error, and the stack it leaves.
fn tlk_table_string(cells: [Value; 2]) -> (bool, Vec<Value>) {
    let [below, top] = cells;
    let cells = [Value::Int(7), below, top];
    script_run(
        &mut World::default(),
        Some(&two_strings()),
        GET_TLK_TABLE_STRING,
        &cells,
        2,
    )
}

/// GetTlkTableString(id, gender) as a script calls it: the gender pushed first, the id last.
fn get_tlk_table_string(id: i32, gender: i32) -> (bool, Vec<Value>) {
    tlk_table_string([Value::Int(gender), Value::Int(id)])
}

/// 0x00654BA8 pops the id first (it is handed to `CTlkTable::GetString`, 0x00654C13), 0x00654BE4 the gender second;
/// both are taken off and one string is pushed, the cell beneath left where it was. 0x00654C23 then 0x00654C41: the
/// talk table's string of the id is pushed as a string.
#[test]
fn get_tlk_table_string_0x00654b50_pops_the_id_then_the_gender_and_pushes_its_string() {
    assert_eq!(
        get_tlk_table_string(43, 0),
        (true, vec![Value::Int(7), text("Lothering")])
    );
    assert_eq!(get_tlk_table_string(42, 1).1[1], text("Ostagar"));
    assert_eq!(get_tlk_table_string(43, 1).1[1], text("Lothering"));
    // The id is the cell on top: swapped, 0 is the id (no string) and 43 the gender.
    let swapped = tlk_table_string([Value::Int(43), Value::Int(0)]);
    assert_eq!(swapped, (true, vec![Value::Int(7), text("")]));
}

/// 0x00654C1A: `CTlkTable::GetString` is handed the id alone (its third argument the constant 0), so gender 0, 1,
/// or one the exe turns into 0 (0x00654C07) all answer the same string.
#[test]
fn get_tlk_table_string_0x00654b50_answers_the_same_string_for_any_gender() {
    for gender in [0, 1, 2, -1, i32::MAX] {
        let (run, stack) = get_tlk_table_string(42, gender);
        assert!(run, "gender {gender}");
        assert_eq!(stack[1], text("Ostagar"), "gender {gender}");
    }
}

/// 0x00654B84: the string pushed starts empty, and a lookup that finds nothing (GetString's 0) leaves it so: an id
/// no table has, -1 among them, pushes "" and the command still succeeds (0x00654C85).
#[test]
fn get_tlk_table_string_0x00654b50_pushes_the_empty_string_for_an_id_no_table_has() {
    for id in [0, 44, -1] {
        assert_eq!(
            get_tlk_table_string(id, 0),
            (true, vec![Value::Int(7), text("")]),
            "id {id}"
        );
    }
    // No talk table at all: the same empty string.
    let cells = [Value::Int(0), Value::Int(42)];
    let no_table = script_run(&mut World::default(), None, GET_TLK_TABLE_STRING, &cells, 2);
    assert_eq!(no_table, (true, vec![text("")]));
}

/// 0x00654BAF and 0x00654BEB: a pop that fails (a cell that is no int, or no cell) fails the command (0xFFFFFD81)
/// with nothing pushed; the run fails and its stack goes back to where it began.
#[test]
fn get_tlk_table_string_0x00654b50_fails_without_a_push_where_a_pop_fails() {
    // The id is no int: the first pop fails; the gender is no int: the second pop fails after the id's.
    for cells in [[Value::Int(0), text("42")], [Value::Float(0.0), Value::Int(42)]] {
        let (run, stack) = tlk_table_string(cells);
        assert!(!run);
        assert!(!stack.contains(&text("Ostagar")), "{stack:?}");
    }
}

/// A script that pushes the int 7, then `cell`, then calls IsStringEmpty on it: whether the run ended without an
/// error, and the stack it leaves.
fn is_string_empty(cell: Value) -> (bool, Vec<Value>) {
    script_run(&mut World::default(), None, IS_STRING_EMPTY, &[Value::Int(7), cell], 1)
}

/// IsStringEmpty 0x00657D80 pops one string (0x00657DCA) and pushes one int (0x00657DFB): the cell beneath stays.
/// 0x00657DF3-0x00657DF7: a string of length 0 pushes 1; only the length is tested, so any string with a character,
/// whitespace alone too, pushes 0.
#[test]
fn is_string_empty_0x00657d80_pushes_whether_the_string_has_length_zero() {
    for (s, empty) in [("", 1), ("a", 0), (" ", 0), ("\t", 0), ("\n", 0), ("Redcliffe", 0)] {
        assert_eq!(
            is_string_empty(text(s)),
            (true, vec![Value::Int(7), Value::Int(empty)]),
            "{s:?}"
        );
    }
}

/// 0x00657DD1: StackPopString takes only a string's cell (tag 5, 0x00A2F4E7), so an int, an object or a resource on
/// top fails the command (0xFFFFFD81) with no int pushed; the run fails.
#[test]
fn is_string_empty_0x00657d80_fails_without_a_push_where_the_cell_is_no_string() {
    for cell in [Value::Int(0), Value::Object(OBJECT_INVALID), resource("")] {
        let (run, stack) = is_string_empty(cell.clone());
        assert!(!run, "{cell:?}");
        assert!(!stack.contains(&Value::Int(1)), "{cell:?}: {stack:?}");
        assert!(
            !stack.iter().skip(1).any(|v| matches!(v, Value::Int(_))),
            "{cell:?}: {stack:?}"
        );
    }
}

/// `command` called with `popped` (the first popped first) and [`two_strings`] as the talk table: the stack it
/// leaves.
fn with_strings(world: &mut World, command: u16, popped: &[Value]) -> Vec<Value> {
    let cells: Vec<Value> = popped.iter().rev().cloned().collect();
    let (run, stack) = script_run(world, Some(&two_strings()), command, &cells, popped.len() as u8);
    assert!(run, "{command}");
    stack
}

/// GetName(object) as a script calls it.
fn get_name(world: &mut World, o: u32) -> Vec<Value> {
    with_strings(world, GET_NAME, &[Value::Object(o)])
}

/// GetName (0x0066BBA0): an object found by `GetObjectById` (0x0066BC1D) answers its name attribute's text (+0xD4,
/// `LocString::GetText` at 0x0066BC33): the text SetName gave it, also over a strref SetLocName gave before (the
/// text is there, so `GetText` 0x004D1EB0 does not look the strref up). One object popped, one string pushed
/// (0x0066BCB7); the name is left as it was.
#[test]
fn get_name_0x0066bba0_answers_the_name_set_name_gave() {
    use crate::scripting::commands::names::{SET_LOC_NAME, SET_NAME};
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    with_strings(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
    assert_eq!(get_name(&mut w, c), [text("Rex")]);
    assert_eq!(get_name(&mut w, c), [text("Rex")]);
    assert_eq!(w.get(c).unwrap().name.text.as_deref(), Some("Rex"));
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    with_strings(&mut w, SET_LOC_NAME, &[Value::Object(d), Value::Int(42)]);
    with_strings(&mut w, SET_NAME, &[Value::Object(d), text("Rex")]);
    assert_eq!(get_name(&mut w, d), [text("Rex")]);
}

/// GetName (0x0066BBA0): the name attribute given a strref by SetLocName answers the talk table's text of it.
#[test]
fn get_name_0x0066bba0_answers_the_strrefs_text_set_loc_name_gave() {
    use crate::scripting::commands::names::{SET_LOC_NAME, SET_NAME};
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    with_strings(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
    with_strings(&mut w, SET_LOC_NAME, &[Value::Object(c), Value::Int(42)]);
    assert_eq!(get_name(&mut w, c), [text("Ostagar")]);
}

/// GetName (0x0066BBA0): an area (`GetAreaById` at 0x0066BC4F) answers the text of its `.are` Name LocString
/// (+0x158, 0x0066BC5E), not its tag; one with no Name answers the LocString's default, "". The branch at
/// 0x0066BC58 has that one `LocString::GetText` of the area's +0x158; the +0xD4 name attribute is the object
/// branch's (0x0066BC26), so a name string held on an area changes nothing of its answer.
#[test]
fn get_name_0x0066bba0_an_area_answers_its_are_name() {
    use crate::world::area as area_rules;
    use crate::world::state::script_variables::Locals;
    for held in [None, Some("Other")] {
        let mut w = World::default();
        let named = area_rules::add_area_object(&mut w, None, "ost100ar", "", Locals::default(), Some(43));
        let unnamed = area_rules::add_area_object(&mut w, None, "other", "", Locals::default(), None);
        for a in [named, unnamed] {
            w.get_mut(a).unwrap().name.text = held.map(Into::into);
        }
        assert_eq!(get_name(&mut w, named), [text("Lothering")], "{held:?}");
        assert_eq!(get_name(&mut w, unnamed), [text("")], "{held:?}");
    }
}

/// GetName (0x0066BBA0): the module (`GetModuleById` at 0x0066BC7A) answers its name (`CCModule::ForScript_GetName`
/// 0x0051B370, +0x230, at 0x0066BC8A), not its tag; an empty name answers "".
#[test]
fn get_name_0x0066bba0_the_module_answers_its_name() {
    let mut w = World::default();
    let module = w.module();
    w.module_lists_mut().module_name = "Single Player".into();
    assert_eq!(get_name(&mut w, module), [text("Single Player")]);
    w.module_lists_mut().module_name = String::new();
    assert_eq!(get_name(&mut w, module), [text("")]);
}

/// GetName (0x0066BBA0): the party is found by none of `GetObjectById`, `GetAreaById` and `GetModuleById`, and
/// answers the empty string the handler began with (0x0066BBDA), even with a name or strref of its own; so does an
/// id naming nothing, OBJECT_INVALID among them.
#[test]
fn get_name_0x0066bba0_the_party_or_no_object_answers_empty() {
    let mut w = World::default();
    let party = w.party();
    w.get_mut(party).unwrap().name.text = Some("Wardens".into());
    w.get_mut(party).unwrap().name.strref = Some(42);
    let none = w.module() + 1000;
    assert!(w.get(none).is_none());
    for o in [party, none, OBJECT_INVALID] {
        assert_eq!(get_name(&mut w, o), [text("")], "{o}");
    }
}

/// `ScriptCommand::TOSTRING` (0x00668F30): one value popped (0x00668F96) and one string pushed (0x00669071), the
/// cell beneath left under it; an int is written by `ForScript_IntToString` (0x004C2B10 at 0x00668FE7) as its
/// signed decimal text.
#[test]
fn to_string_0x00668f30_writes_an_int_as_signed_decimal() {
    let (mut w, _) = world();
    assert_eq!(to_string(&mut w, Value::Int(65)), [text("65")]);
    assert_eq!(to_string(&mut w, Value::Int(-7)), [text("-7")]);
    assert_eq!(to_string(&mut w, Value::Int(i32::MIN)), [text("-2147483648")]);
    let hero = w.hero();
    let stack = crate::test_support::call_counted(&mut w, hero, TO_STRING, &[Value::Int(3), Value::Int(7)], 1);
    assert_eq!(stack, [Value::Int(7), text("3")]);
}

/// 0x00668F30: an object that is a `CCObject` (the slot +0x18 cast) answers its tag (+0xB8, read at 0x00669037),
/// not its name or resref.
#[test]
fn to_string_0x00668f30_answers_an_objects_tag() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "guard_01", "guard", area, Vec3::ZERO);
    w.get_mut(c).unwrap().name.text = Some("Rex".into());
    let p = w.add(ObjectType::Placeable, "chest_02", "chest", area, Vec3::ZERO);
    assert_eq!(to_string(&mut w, Value::Object(c)), [text("guard_01")]);
    assert_eq!(to_string(&mut w, Value::Object(p)), [text("chest_02")]);
}

/// 0x00668F30: an id `GetGameObjectById` (0x005D5840) finds nothing for skips the assign (the JZ at 0x0066901F) and
/// pushes the empty string, OBJECT_INVALID too.
#[test]
fn to_string_0x00668f30_answers_empty_for_an_id_naming_nothing() {
    let (mut w, _) = world();
    let none = w.module() + 1000;
    assert!(w.get(none).is_none());
    assert_eq!(to_string(&mut w, Value::Object(none)), [text("")]);
    assert_eq!(to_string(&mut w, Value::Object(OBJECT_INVALID)), [text("")]);
}

/// 0x00668F30: the module, an area and the party are game objects but no `CCObject` (the slot +0x18 cast null, the
/// JZ at 0x0066902C): each answers "OBJECT_INVALID" (0x00B082C0), not its tag.
#[test]
fn to_string_0x00668f30_answers_object_invalid_for_the_module_an_area_and_the_party() {
    let (mut w, area) = world();
    let (module, party) = (w.module(), w.party());
    for o in [module, area, party] {
        assert!(w.get(o).is_some(), "{o}");
        assert_eq!(to_string(&mut w, Value::Object(o)), [text("OBJECT_INVALID")], "{o}");
    }
}

/// 0x00668F30: any type other than int, float and object (the JNZ at 0x00669009), a string or a resource, answers
/// "(can not cast variable to string)" (0x00B08328), not its own text.
#[test]
fn to_string_0x00668f30_refuses_any_other_type() {
    let (mut w, _) = world();
    let refusal = [text("(can not cast variable to string)")];
    assert_eq!(to_string(&mut w, text("x")), refusal);
    assert_eq!(to_string(&mut w, resource("r")), refusal);
}
