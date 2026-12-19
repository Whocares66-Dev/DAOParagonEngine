use super::script_test_support::assert_pop_failure;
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

/// FloatToWide 0x004C2B80 passes 31 units to swprintf, including the terminator
/// (0x008E78D8). Check both sides of the 30-character limit without depending on
/// the CRT's low digits for very large floats.
#[test]
fn float_to_string_preserves_up_to_thirty_units() {
    assert_eq!(float_to_string(12345678.0), "12345678.000000");
    assert_eq!(float_to_string(-16777216.0), "-16777216.000000");
    for (value, length, prefix, decimals) in [
        (1e22, 29, "9999999778196308", Some("000000")),
        (1e23, 30, "9999999778196308", Some("000000")),
        (-1e23, 30, "-9999999778196308", Some("00000")),
        (1e30, 30, "10000000150474662", None),
        (-1e30, 30, "-10000000150474662", None),
    ] {
        let s = float_to_string(value);
        assert_eq!(s.chars().count(), length, "{s}");
        assert!(s.starts_with(prefix), "{s}");
        assert_eq!(s.split_once('.').map(|(_, fraction)| fraction), decimals, "{s}");
    }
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

/// GetTlkTableString 0x00654B50 pops id then gender. CTlkTable::GetString
/// (0x004E4990) looks up only the id and leaves the empty string for a miss.
#[test]
fn get_tlk_table_string_uses_the_id_on_top_of_the_stack() {
    for (id, gender, expected) in [
        (43, 0, "Lothering"),
        (43, 1, "Lothering"),
        (0, 43, ""), // Swapped arguments.
        (42, 0, "Ostagar"),
        (42, 1, "Ostagar"),
        (42, 2, "Ostagar"),
        (42, -1, "Ostagar"),
        (42, i32::MAX, "Ostagar"),
        (0, 0, ""),
        (44, 0, ""),
        (-1, 0, ""),
    ] {
        assert_eq!(
            tlk_table_string([Value::Int(gender), Value::Int(id)]),
            (true, vec![Value::Int(7), text(expected)]),
            "id {id}, gender {gender}"
        );
    }
    let cells = [Value::Int(0), Value::Int(42)];
    let no_table = script_run(&mut World::default(), None, GET_TLK_TABLE_STRING, &cells, 2);
    assert_eq!(no_table, (true, vec![text("")]));
}

/// 0x00654BAF and 0x00654BEB: a pop that fails (a cell that is no int, or no cell) fails the command (0xFFFFFD81)
/// with nothing pushed; the run fails and its stack goes back to where it began.
#[test]
fn get_tlk_table_string_0x00654b50_fails_without_a_push_where_a_pop_fails() {
    // The id is no int: the first pop fails; the gender is no int: the second pop fails after the id's.
    for (cells, remaining) in [
        ([Value::Int(0), text("42")], 2),
        ([Value::Float(0.0), Value::Int(42)], 1),
    ] {
        assert_pop_failure(
            &mut World::default(),
            Some(&two_strings()),
            GET_TLK_TABLE_STRING,
            &cells,
            remaining,
        );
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
        assert_pop_failure(&mut World::default(), None, IS_STRING_EMPTY, &[cell], 1);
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

/// GetName 0x0066BBA0 uses LocString::GetText (0x004D1EB0) on the creature's name.
/// SetText (0x004D1BB0) replaces the display text and preserves the string id that
/// GetNameStrref (0x00669370) reads.
#[test]
fn get_name_resolves_the_last_literal_or_localized_name() {
    use crate::scripting::commands::names::{GET_NAME_STRREF, SET_LOC_NAME, SET_NAME};
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (command, value, expected, strref) in [
        (SET_NAME, text("Rex"), "Rex", -1),
        (SET_LOC_NAME, Value::Int(42), "Ostagar", 42),
        (SET_NAME, text("Dog"), "Dog", 42),
    ] {
        with_strings(&mut w, command, &[Value::Object(c), value]);
        assert_eq!(get_name(&mut w, c), [text(expected)]);
        assert_eq!(
            with_strings(&mut w, GET_NAME_STRREF, &[Value::Object(c)]),
            [Value::Int(strref)]
        );
        assert_eq!(get_name(&mut w, c), [text(expected)]);
    }
}

/// GetName (0x0066BBA0) reads the area's .are Name. SetName (0x0066BA00) only
/// changes CCObjects, so it cannot replace the area's name or supply a missing one.
#[test]
fn get_name_0x0066bba0_an_area_answers_its_are_name() {
    use crate::scripting::commands::names::SET_NAME;
    use crate::world::area::add_area_object;
    use crate::world::state::script_variables::Locals;
    let mut w = World::default();
    for (resref, name, expected) in [("ost100ar", Some(43), "Lothering"), ("other", None, "")] {
        let area = add_area_object(&mut w, None, resref, "", Locals::default(), name);
        assert_eq!(get_name(&mut w, area), [text(expected)]);
        with_strings(&mut w, SET_NAME, &[Value::Object(area), text("Other")]);
        assert_eq!(get_name(&mut w, area), [text(expected)]);
    }
}

/// SetLocName (0x00664440) returns on a failed GetObjectById (0x005D5BE0).
/// GetName (0x0066BBA0) has a separate lookup for an area's .are Name.
#[test]
fn set_loc_name_cannot_change_an_area_name() {
    use crate::scripting::commands::names::SET_LOC_NAME;
    use crate::world::area::add_area_object;
    use crate::world::state::script_variables::Locals;
    let mut w = World::default();
    let area = add_area_object(&mut w, None, "ost100ar", "", Locals::default(), Some(43));
    with_strings(&mut w, SET_LOC_NAME, &[Value::Object(area), Value::Int(42)]);
    assert_eq!(get_name(&mut w, area), [text("Lothering")]);
}

/// GetName (0x0066BBA0) checks the module last (0x0051B370). The party and
/// missing ids leave the answer empty even if the module itself has a name.
#[test]
fn get_name_only_reads_the_module_name_for_the_module() {
    let mut w = World::default();
    let (module, party) = (w.module(), w.party());
    w.get_mut(party).unwrap().name.text = Some("Wardens".into());
    w.get_mut(party).unwrap().name.strref = Some(42);
    for name in ["Single Player", ""] {
        w.module_lists_mut().module_name = name.into();
        for (id, expected) in [(module, name), (party, ""), (module + 1000, ""), (OBJECT_INVALID, "")] {
            assert_eq!(get_name(&mut w, id), [text(expected)], "object {id}, module {name:?}");
        }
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

/// ToString 0x00668F30 pushes the CCObject tag (0x00669037), "OBJECT_INVALID" if the
/// cast fails (0x0066902C), or an empty string when the id names nothing (0x0066901F): the
/// party is no entry of the game object array `GetGameObjectById` (0x005D5840) looks in, so
/// its id names nothing there.
#[test]
fn to_string_distinguishes_object_tags_from_failed_casts_and_missing_ids() {
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "guard_01", "guard", area, Vec3::ZERO);
    w.get_mut(c).unwrap().name.text = Some("Rex".into());
    let p = w.add(ObjectType::Placeable, "chest_02", "chest", area, Vec3::ZERO);
    for (id, expected) in [
        (c, "guard_01"),
        (p, "chest_02"),
        (w.module(), "OBJECT_INVALID"),
        (area, "OBJECT_INVALID"),
        (w.party(), ""),
        (w.module() + 1000, ""),
        (OBJECT_INVALID, ""),
    ] {
        assert_eq!(to_string(&mut w, Value::Object(id)), [text(expected)], "{id}");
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
