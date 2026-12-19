use crate::scripting::commands::gui::tests_support::tests::st;
use crate::scripting::commands::names::{SET_DEATH_HINT, SET_LOAD_HINT};
use crate::scripting::contract_tests::{Given, calling, run_given};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;

/// A hint host: tables 205, 206 and 272, each with rows 1 to 4 whose StrRef (matched by column hash) is given here;
/// row 5 of 205 and of 206 has a StrRef of 0 and row 6 of -1.
const HINTS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (205, "StrRef", 1, 20501),
        (205, "StrRef", 2, 20502),
        (205, "StrRef", 3, 20503),
        (205, "StrRef", 4, 20504),
        (205, "StrRef", 5, 0),
        (205, "StrRef", 6, -1),
        (206, "StrRef", 1, 20601),
        (206, "StrRef", 2, 20602),
        (206, "StrRef", 3, 20603),
        (206, "StrRef", 4, 20604),
        (206, "StrRef", 5, 0),
        (206, "StrRef", 6, -1),
        (272, "StrRef", 1, 27201),
        (272, "StrRef", 2, 27202),
        (272, "StrRef", 3, 27203),
        (272, "StrRef", 4, 27204),
    ],
    ..crate::test_support::Tables::NONE
};

/// Runs `command` (SetDeathHint or SetLoadHint) with `cells` (the first on top) and the [`HINTS`] host, or none:
/// whether it ran and the stack left.
fn hint_with(w: &mut World, command: u16, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
    let mut ops = calling(command, cells.len() as u8, cells);
    ops.push(Op::Retn);
    let given = Given {
        tables: host.then_some(&HINTS as &dyn crate::world::game::Data),
        ..Given::default()
    };
    let ran = run_given(w, OBJECT_INVALID, ops, given);
    (ran.ok(), ran.stack)
}

fn set_death_hint_with(w: &mut World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
    hint_with(w, SET_DEATH_HINT, cells, host)
}

fn set_load_hint_with(w: &mut World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
    hint_with(w, SET_LOAD_HINT, cells, host)
}

/// `ScriptCommand::SETDEATHHINT` 0x00660DC0: the hint is the StrRef (hash 0x406341BE, 0x00660E7A) of the row in the
/// table, read by the table's int getter (0x00660E82).
#[test]
fn set_death_hint_0x00660dc0_reads_the_rows_strref_by_its_hash() {
    assert_eq!(crate::gui::script_commands::set_death_hint(&HINTS, 272, 3), Some(27203));
    assert_eq!(crate::gui::script_commands::set_death_hint(&HINTS, 205, 1), Some(20501));
}

/// One argument: the table stays 205, deathhints (0x00660E1D), the second pop skipped (`JL` at 0x00660E25). Two
/// arguments: the second is popped (0x00660E32) and is the table.
#[test]
fn set_death_hint_0x00660dc0_takes_table_205_or_the_second_argument() {
    for (cells, hint) in [(&[I(2)][..], 20502), (&[I(2), I(272)][..], 27202)] {
        let mut w = World::default();
        let (ran, _) = set_death_hint_with(&mut w, cells, true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(hint), "{cells:?}");
    }
}

/// The StrRef read is made a LocString as it is (0x00660E88-0x00660E91): 0 and a negative one are set too.
#[test]
fn set_death_hint_0x00660dc0_sets_a_strref_of_0_or_below() {
    let mut w = World::default();
    set_death_hint_with(&mut w, &[I(1)], true);
    set_death_hint_with(&mut w, &[I(5)], true);
    assert_eq!(w.interface().death_hint, Some(0));
    set_death_hint_with(&mut w, &[I(6)], true);
    assert_eq!(w.interface().death_hint, Some(u32::MAX));
}

/// A row the table has not: the getter answers false (`JZ` at 0x00660E86) and the earlier hint stays. A table the
/// install has not: `FindTable` answers null (`JZ` at 0x00660E6A) and the earlier hint stays; so too with no tables
/// at all.
#[test]
fn set_death_hint_0x00660dc0_keeps_the_hint_for_a_row_or_table_not_found() {
    let mut w = World::default();
    set_death_hint_with(&mut w, &[I(3)], true);
    let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
    assert!(ran);
    assert_eq!(w.interface().death_hint, Some(20503));
    set_death_hint_with(&mut w, &[I(3), I(272)], true);
    let (ran, _) = set_death_hint_with(&mut w, &[I(3), I(17)], true);
    assert!(ran);
    assert_eq!(w.interface().death_hint, Some(27203));
    let (ran, _) = set_death_hint_with(&mut w, &[I(1)], false);
    assert!(ran);
    assert_eq!(w.interface().death_hint, Some(27203));
}

/// After the death screen's close (`GUIDeath::Close` 0x0072E250 empties the hint), a row not found keeps that empty
/// hint, not the one from before the close; a row found sets its own.
#[test]
fn set_death_hint_0x00660dc0_after_gui_death_close_0x0072e250_keeps_the_emptied_hint() {
    let mut w = World::default();
    set_death_hint_with(&mut w, &[I(3)], true);
    crate::game_modes::screens::gui_death_close(w.interface_mut());
    let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
    assert!(ran);
    assert_eq!(w.interface().death_hint, None);
    set_death_hint_with(&mut w, &[I(2)], true);
    assert_eq!(w.interface().death_hint, Some(20502));
}

/// The command pushes nothing (0x00660EC1); a failed pop of either int fails it (-639, 0x00660E00): with nothing to
/// pop, or a table that is not an int.
#[test]
fn set_death_hint_0x00660dc0_pushes_nothing_and_fails_a_failed_pop() {
    let mut w = World::default();
    let (ran, stack) = set_death_hint_with(&mut w, &[I(1), I(205)], true);
    assert!(ran);
    assert!(stack.is_empty());
    let (ran, _) = set_death_hint_with(&mut w, &[I(1), st("x")], true);
    assert!(!ran);
    assert_eq!(w.interface().death_hint, Some(20501));
    let (ran, _) = set_death_hint_with(&mut w, &[st("x")], true);
    assert!(!ran);
}

/// `ScriptCommand::SETLOADHINT` 0x00660EE0: the hint is the StrRef (hash 0x406341BE, 0x00660F9A) of the row in the
/// table, read by the table's int getter (0x00660FA2), and set through the command.
#[test]
fn set_load_hint_0x00660ee0_reads_the_rows_strref_by_its_hash() {
    assert_eq!(crate::gui::script_commands::set_load_hint(&HINTS, 272, 3), Some(27203));
    assert_eq!(crate::gui::script_commands::set_load_hint(&HINTS, 206, 1), Some(20601));
    let mut w = World::default();
    let (ran, _) = set_load_hint_with(&mut w, &[I(2), I(272)], true);
    assert!(ran);
    assert_eq!(w.interface().load_hint, Some(27202));
}

/// One argument: the table stays 206, loadhints (0x00660F3D), the second pop skipped (`JL` at 0x00660F45).
#[test]
fn set_load_hint_0x00660ee0_takes_table_206_with_one_argument() {
    let mut w = World::default();
    let (ran, _) = set_load_hint_with(&mut w, &[I(2)], true);
    assert!(ran);
    assert_eq!(w.interface().load_hint, Some(20602));
}

/// The StrRef read is made a LocString as it is (0x00660FA8-0x00660FB1): 0 and a negative one are set too.
#[test]
fn set_load_hint_0x00660ee0_sets_a_strref_of_0_or_below() {
    let mut w = World::default();
    set_load_hint_with(&mut w, &[I(1)], true);
    set_load_hint_with(&mut w, &[I(5)], true);
    assert_eq!(w.interface().load_hint, Some(0));
    set_load_hint_with(&mut w, &[I(6)], true);
    assert_eq!(w.interface().load_hint, Some(u32::MAX));
}

/// A row the table has not (`JZ` at 0x00660FA6) or a table the install has not (`JZ` at 0x00660F8A), or no tables
/// at all: the command succeeds and the earlier hint stays.
#[test]
fn set_load_hint_0x00660ee0_keeps_the_hint_for_a_row_or_table_not_found() {
    let mut w = World::default();
    set_load_hint_with(&mut w, &[I(3)], true);
    for (cells, host) in [(&[I(99)][..], true), (&[I(3), I(17)][..], true), (&[I(1)][..], false)] {
        let (ran, _) = set_load_hint_with(&mut w, cells, host);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(20603), "{cells:?}, tables {host}");
    }
}

/// Each found row replaces the hint whole: the last found is kept, and the death hint's command leaves it.
#[test]
fn set_load_hint_0x00660ee0_the_last_found_row_wins() {
    let mut w = World::default();
    set_load_hint_with(&mut w, &[I(3)], true);
    set_load_hint_with(&mut w, &[I(4), I(272)], true);
    assert_eq!(w.interface().load_hint, Some(27204));
    set_death_hint_with(&mut w, &[I(1)], true);
    assert_eq!(w.interface().load_hint, Some(27204));
    set_load_hint_with(&mut w, &[I(1)], true);
    assert_eq!(w.interface().load_hint, Some(20601));
}

/// The command pushes nothing (0x00660FD7); a failed pop of either int fails it (-639, 0x00660F20) and sets
/// nothing.
#[test]
fn set_load_hint_0x00660ee0_pushes_nothing_and_fails_a_failed_pop() {
    let mut w = World::default();
    let (ran, stack) = set_load_hint_with(&mut w, &[I(1), I(206)], true);
    assert!(ran);
    assert!(stack.is_empty());
    for cells in [&[I(2), st("x")][..], &[st("x")][..]] {
        let (ran, _) = set_load_hint_with(&mut w, cells, true);
        assert!(!ran);
        assert_eq!(w.interface().load_hint, Some(20601));
    }
}
