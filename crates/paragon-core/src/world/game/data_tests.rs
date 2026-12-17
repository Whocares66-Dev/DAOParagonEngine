use super::Data;
use super::script_test_support::assert_pop_failure;
use super::script_test_support::resource;
use super::script_test_support::script_run;
use super::script_test_support::text;
use crate::game::party::tests_support::run_with;
use crate::scripting::commands::names::GET_M2DA_COLUMNS;
use crate::scripting::commands::names::GET_M2DA_FLOAT;
use crate::scripting::commands::names::GET_M2DA_INT;
use crate::scripting::commands::names::GET_M2DA_RESOURCE;
use crate::scripting::commands::names::GET_M2DA_STRING;
use crate::scripting::commands::names::GET_PLOT_ENTRY_NAME;
use crate::scripting::commands::names::GET_PLOT_FLAG_NAME;
use crate::scripting::commands::names::GET_PLOT_RES_REF;
use crate::scripting::value::Value;
use crate::world::World;

/// GetM2DAColumns run straight on a stack holding `stack`, with table 98 of 7 columns and table 99 of none for
/// tables where `tables`: the command's answer and the stack it leaves.
fn get_m2da_columns(tables: bool, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
    let data = crate::test_support::TableRows::default().columns(98, 7).columns(99, 0);
    let tables = tables.then_some(&data as &dyn Data);
    run_with(&mut World::default(), tables, GET_M2DA_COLUMNS, stack, 0)
}

/// GetM2DAColumns 0x00654AE0 replaces the table id with the count, or zero for a missing table.
/// A host with no tables is the same as a host missing that id.
#[test]
fn get_m2da_columns_pushes_the_column_count_or_zero() {
    for (tables, id, count) in [
        (true, 98, 7),
        (true, 99, 0),
        (true, 97, 0),
        (true, -1, 0),
        (false, 98, 0),
    ] {
        let answer = get_m2da_columns(tables, &[Value::Int(5), Value::Int(id)]);
        assert_eq!(
            answer,
            (Ok(()), vec![Value::Int(5), Value::Int(count)]),
            "{tables} {id}"
        );
    }
}

/// 0x00654AFC-0x00654B00: a pop that fails (an empty stack, a top that is no int) fails the command, nothing
/// pushed.
#[test]
fn get_m2da_columns_0x00654ae0_fails_and_pushes_nothing_where_the_pop_fails() {
    let (answer, stack) = get_m2da_columns(true, &[]);
    assert!(answer.is_err());
    assert!(stack.is_empty(), "{stack:?}");
    let (answer, stack) = get_m2da_columns(true, &[Value::Int(5), Value::Float(98.0)]);
    assert!(answer.is_err());
    assert_eq!(stack, [Value::Int(5), Value::Float(98.0)]);
}

/// A host whose table 5 holds a cell at row 2, column `Label`, and whose table named "named" (number -1) holds
/// another there; nothing else: ints 7 and 11, floats 1.5 and 2.25, strings "Ostagar" and "Lothering". Each lookup
/// is written down as asked: (table, column, row, file).
#[derive(Default)]
struct OneCell {
    asked: std::cell::RefCell<Vec<(i32, String, i32, String)>>,
}

impl OneCell {
    fn ask<T>(&self, table: i32, column: &str, row: i32, file: &str, at_5: T, named: T) -> Option<T> {
        self.asked
            .borrow_mut()
            .push((table, column.to_owned(), row, file.to_owned()));
        if !column.eq_ignore_ascii_case("Label") {
            return None;
        }
        match (table, row, file) {
            (5, 2, _) => Some(at_5),
            (-1, 2, "named") => Some(named),
            _ => None,
        }
    }

    fn columns_asked(&self) -> Vec<String> {
        self.asked.borrow().iter().map(|a| a.1.clone()).collect()
    }
}

impl Data for OneCell {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.ask(table, column, row, file, 7, 11)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.ask(table, column, row, file, 1.5, 2.25)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.ask(table, column, row, file, "Ostagar".to_owned(), "Lothering".to_owned())
    }
}

/// One of the four M2DA getters, which share their pops and their lookup, with what it pushes for table 5's cell of
/// [`OneCell`], for table "named"'s, and for no cell.
struct Getter {
    command: u16,
    at_5: Value,
    named: Value,
    none: Value,
}

/// GETM2DAINT 0x006544F0, GETM2DAFLOAT 0x006547C0, GETM2DARESOURCE 0x00654150 and GETM2DASTRING 0x00653EF0, in that
/// order.
fn getters() -> [Getter; 4] {
    [
        Getter {
            command: GET_M2DA_INT,
            at_5: Value::Int(7),
            named: Value::Int(11),
            none: Value::Int(0),
        },
        Getter {
            command: GET_M2DA_FLOAT,
            at_5: Value::Float(1.5),
            named: Value::Float(2.25),
            none: Value::Float(0.0),
        },
        Getter {
            command: GET_M2DA_RESOURCE,
            at_5: resource("Ostagar"),
            named: resource("Lothering"),
            none: resource(""),
        },
        Getter {
            command: GET_M2DA_STRING,
            at_5: text("Ostagar"),
            named: text("Lothering"),
            none: text(""),
        },
    ]
}

/// A script that pushes 9, then calls the M2DA `command` with `args` (the first popped first) over `host`, or no
/// tables: the stack it leaves.
fn get_m2da(command: u16, host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
    let mut cells = vec![Value::Int(9)];
    cells.extend(args.iter().rev().cloned());
    let (run, stack) = script_run(
        &mut World::default(),
        host.map(|h| h as &dyn Data),
        command,
        &cells,
        args.len() as u8,
    );
    assert!(run, "{command}");
    stack
}

/// The M2DA `command` run straight on a stack holding `stack` over [`OneCell`], its count the cells given (a getter
/// pops its file name for more than 3 arguments alone): its answer and the stack it leaves.
fn get_m2da_raw(command: u16, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
    let args = u8::try_from(stack.len()).expect("a few cells");
    run_with(&mut World::default(), Some(&OneCell::default()), command, stack, args)
}

/// Each getter pops the table, the column, the row, then for more than 3 arguments the file name; a call of 3 has
/// the empty name and still answers, the cell beneath kept. [GETM2DAINT: 0x00654564, 0x006545A3, 0x006545B7, the
/// name at 0x006545D5, `CMP argc,3 / JLE` at 0x006545C0; GETM2DAFLOAT: 0x00654836, 0x00654875, 0x00654889,
/// 0x006548A7, 0x00654892; GETM2DARESOURCE: 0x006541D4, 0x00654229, 0x0065423D, 0x0065425B, 0x00654246;
/// GETM2DASTRING: 0x00653F74, 0x00653FC9, 0x00653FDD, 0x00653FFB, 0x00653FE6]
#[test]
fn get_m2da_getters_pop_the_file_name_only_for_more_than_three() {
    for g in getters() {
        let host = OneCell::default();
        let three = get_m2da(g.command, Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(three, [Value::Int(9), g.at_5.clone()], "{}", g.command);
        let args = [Value::Int(5), text("Label"), Value::Int(2), text("file")];
        assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.at_5.clone()]);
        // Even when argc counts an extra cell, only the four defined parameters are popped.
        let extra = [Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)];
        assert_eq!(get_m2da_raw(g.command, &extra), (Ok(()), vec![Value::Int(1), g.at_5]));
        assert_eq!(
            *host.asked.borrow(),
            [
                (5, "Label".to_owned(), 2, String::new()),
                (5, "Label".to_owned(), 2, "file".to_owned())
            ],
            "{}",
            g.command
        );
    }
}

/// A pop that fails (an empty stack, an argument of the wrong type) ends the command with an error and pushes
/// nothing. [GETM2DAINT 0x006544F0, GETM2DAFLOAT 0x006547C0, GETM2DARESOURCE 0x00654150,
/// GETM2DASTRING 0x00653EF0]
#[test]
fn get_m2da_getters_fail_and_push_nothing_where_a_pop_fails() {
    for g in getters() {
        let (answer, stack) = get_m2da_raw(g.command, &[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        // The stack holds the file first (popped last), the table last (popped first).
        // Failed typed pops leave the mismatched cell in place (0x00A2F3C0 and 0x00A2F4C0).
        for (left, bad) in [
            (4, [text(""), Value::Int(2), text("Label"), text("5")]),
            (3, [text(""), Value::Int(2), Value::Int(4), Value::Int(5)]),
            (2, [text(""), Value::Float(2.0), text("Label"), Value::Int(5)]),
            (1, [Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)]),
        ] {
            let (answer, stack) = get_m2da_raw(g.command, &bad);
            assert!(answer.is_err(), "{}: {bad:?}", g.command);
            assert_eq!(stack, &bad[..left], "{}: {bad:?}", g.command);
        }
    }
}

/// Table -1 is found by the file name popped (FindTableByName 0x004E0590), any other number by its number
/// (FindTable 0x004DF580), the name going with it to the host, whose `FindTable` reads the number alone.
/// [GETM2DAINT 0x006545DE-0x00654605; GETM2DAFLOAT 0x006548B0-0x006548D7; GETM2DARESOURCE 0x0065426E-0x0065427A (by
/// number), 0x00654281-0x0065428F (by name); GETM2DASTRING 0x0065401B, FindTable at 0x00654021 (by number),
/// 0x00654019-0x00654032 (by name)]
#[test]
fn get_m2da_getters_find_minus_one_by_name_and_others_by_number() {
    for g in getters() {
        let host = OneCell::default();
        let args = [Value::Int(-1), text("Label"), Value::Int(2), text("named")];
        assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.named]);
        assert_eq!(*host.asked.borrow(), [(-1, "Label".to_owned(), 2, "named".to_owned())]);
        let host = OneCell::default();
        let args = [Value::Int(5), text("Label"), Value::Int(2), text("named")];
        assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.at_5]);
        assert_eq!(host.asked.borrow()[0].0, 5);
    }
}

/// The column is cut of spaces and tabs at its ends only (`ECString::Trim` with 0x00ADEE0C), and handed on in its
/// case to the host, whose column hash (paragon-formats' `gda::hash`) lowers it (`String::ToLowerAscii` 0x004C3970
/// before the CRC 0x004C1150). [GETM2DAINT 0x0065461E-0x00654648; GETM2DAFLOAT 0x006548F0-0x0065491A;
/// GETM2DARESOURCE 0x006542AB (the cut), 0x006542BF-0x006542CE (the hash); GETM2DASTRING 0x0065404E (the cut),
/// 0x00654062 (the hash)]
#[test]
fn get_m2da_getters_trim_the_column_and_leave_its_case_to_the_hash() {
    for g in getters() {
        let host = OneCell::default();
        let ask = |column: &str| get_m2da(g.command, Some(&host), &[Value::Int(5), text(column), Value::Int(2)]);
        for trimmed in [" \tLabel\t ", "\t Label \t"] {
            assert_eq!(
                ask(trimmed),
                [Value::Int(9), g.at_5.clone()],
                "{}: {trimmed:?}",
                g.command
            );
        }
        // An inner space or tab is kept, the ends' cut alone; a newline is no space.
        for kept in ["La bel", "La\tbel", " La bel ", "\nLabel"] {
            assert_eq!(ask(kept), [Value::Int(9), g.none.clone()], "{}: {kept:?}", g.command);
        }
        for cased in ["LaBeL\t", " LABEL", "LABEL\t", "LABEL "] {
            assert_eq!(ask(cased), [Value::Int(9), g.at_5.clone()], "{}: {cased:?}", g.command);
        }
        assert_eq!(
            host.columns_asked(),
            [
                "Label", "Label", "La bel", "La\tbel", "La bel", "\nLabel", "LaBeL", "LABEL", "LABEL", "LABEL"
            ],
            "{}",
            g.command
        );
    }
}

/// GETM2DAINT 0x006544F0, GETM2DAFLOAT 0x006547C0, GETM2DARESOURCE 0x00654150 and
/// GETM2DASTRING 0x00653EF0 pass the row ID through, and return one typed default on a miss.
/// The no-table host models an empty store.
#[test]
fn get_m2da_getters_push_the_empty_answer_for_no_table_or_cell() {
    for g in getters() {
        for (table, column, row, file) in [
            (6, "Label", 2, ""),
            (-1, "Label", 2, "other"),
            (5, "Label", 3, ""),
            (5, "Name", 2, ""),
        ] {
            let host = OneCell::default();
            let args = [Value::Int(table), text(column), Value::Int(row), text(file)];
            let answer = get_m2da(g.command, Some(&host), &args);
            assert_eq!(answer, [Value::Int(9), g.none.clone()], "{}: {args:?}", g.command);
            assert_eq!(*host.asked.borrow(), [(table, column.to_owned(), row, file.to_owned())]);
        }
        let host = OneCell::default();
        let missing = get_m2da(g.command, Some(&host), &[Value::Int(5), text("Label"), Value::Int(40)]);
        assert_eq!(missing, [Value::Int(9), g.none.clone()]);
        assert_eq!(host.asked.borrow()[0].2, 40, "{}", g.command);
        let no_tables = get_m2da(g.command, None, &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(no_tables, [Value::Int(9), g.none]);
    }
}

/// A plot manager holding one plot, GUID "0123ABCD", resref "plt_bears" and PlotName strref 500, listing the flags
/// 3 "BEARS_MET", 130 "BEARS_DEAD" and 7 "BEARS_FLED" in that order, found as `PlotManager::FindPlot` (0x0075E850)
/// finds one.
fn one_plot() -> crate::test_support::Plots {
    crate::test_support::Plots::default().plot(crate::world::plots::plot::PlotData {
        guid: "0123ABCD".into(),
        resref: "plt_bears".into(),
        name: 500,
        flags: [(3, "BEARS_MET"), (130, "BEARS_DEAD"), (7, "BEARS_FLED")]
            .iter()
            .map(|&(id, name)| crate::world::plots::plot::PlotFlagData {
                id,
                name: name.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    })
}

/// A script that pushes 7, then `args` (the last pushed is the first popped), then calls the plot `command`, with
/// [`one_plot`] as the plots where `plots` is set: whether the run ended without an error, and the stack it leaves.
fn plot_command(command: u16, args: &[Value], plots: bool) -> (bool, Vec<Value>) {
    let mut world = World::default();
    if plots {
        one_plot().enter(&mut world);
    }
    let mut cells = vec![Value::Int(7)];
    cells.extend_from_slice(args);
    script_run(&mut world, None, command, &cells, args.len() as u8)
}

/// GetPlotResRef 0x0065FD30 and GetPlotName 0x00660390 each pop a key for FindPlot
/// (0x0075E850, exact GUID or resref). Their defaults are an empty string and strref -1.
#[test]
fn plot_getters_resolve_exact_guids_and_resrefs() {
    for (key, plots, resref, id) in [
        ("plt_bears", true, "plt_bears", 500),
        ("0123ABCD", true, "plt_bears", 500),
        ("plt_wolves", true, "", -1),
        ("PLT_BEARS", true, "", -1),
        ("0123abcd", true, "", -1),
        ("plt_bears", false, "", -1),
    ] {
        for (command, expected) in [(GET_PLOT_RES_REF, text(resref)), (GET_PLOT_ENTRY_NAME, Value::Int(id))] {
            assert_eq!(
                plot_command(command, &[text(key)], plots),
                (true, vec![Value::Int(7), expected]),
                "{command} {key} plots={plots}"
            );
        }
    }
}

/// GetPlotFlagName 0x0065FFB0 pops the plot key and then the flag id. FindFlagStruct
/// (0x0075C250) matches by id even for a defined flag (128 and up).
#[test]
fn get_plot_flag_name_finds_the_flag_by_id_or_returns_empty() {
    for (plot, flag, expected) in [
        ("plt_bears", 3, "BEARS_MET"),
        ("plt_bears", 130, "BEARS_DEAD"),
        ("plt_bears", 7, "BEARS_FLED"),
        ("0123ABCD", 3, "BEARS_MET"),
        ("0123ABCD", 130, "BEARS_DEAD"),
        ("0123ABCD", 7, "BEARS_FLED"),
        ("plt_bears", 4, ""),
        ("plt_bears", 0, ""),
        ("plt_bears", -1, ""),
        ("plt_wolves", 3, ""),
        ("PLT_BEARS", 3, ""),
    ] {
        assert_eq!(
            plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(flag), text(plot)], true),
            (true, vec![Value::Int(7), text(expected)]),
            "{plot} {flag}"
        );
    }
    let no_plots = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(3), text("plt_bears")], false);
    assert_eq!(no_plots, (true, vec![Value::Int(7), text("")]));
}

/// GetPlotResRef (0x0065FD30), GetPlotName (0x00660390) and GetPlotFlagName (0x0065FFB0)
/// each require a party before looking in its plot manager. Loaded data alone is insufficient.
#[test]
fn plot_getters_require_a_party_even_with_loaded_plots() {
    let mut world = World::default();
    one_plot().enter(&mut world);
    world.destroy(world.party());
    let key = text("plt_bears");
    let names = [
        script_run(&mut world, None, GET_PLOT_RES_REF, std::slice::from_ref(&key), 1),
        script_run(&mut world, None, GET_PLOT_ENTRY_NAME, std::slice::from_ref(&key), 1),
        script_run(&mut world, None, GET_PLOT_FLAG_NAME, &[Value::Int(3), key], 2),
    ];
    assert_eq!(
        names,
        [
            (true, vec![text("")]),
            (true, vec![Value::Int(-1)]),
            (true, vec![text("")])
        ]
    );
}

/// GetPlotResRef 0x0065FD30, GetPlotName 0x00660390 and GetPlotFlagName 0x0065FFB0
/// fail before pushing an answer if the plot key or flag has the wrong type.
#[test]
fn plot_getters_abort_on_bad_argument_types() {
    let mut world = World::default();
    one_plot().enter(&mut world);
    for (command, args, remaining) in [
        (GET_PLOT_RES_REF, vec![Value::Int(3)], 1),
        (GET_PLOT_ENTRY_NAME, vec![Value::Float(1.0)], 1),
        (GET_PLOT_FLAG_NAME, vec![Value::Int(3), Value::Int(5)], 2),
        (GET_PLOT_FLAG_NAME, vec![text("x"), text("plt_bears")], 1),
    ] {
        assert_pop_failure(&mut world, None, command, &args, remaining);
    }
}
