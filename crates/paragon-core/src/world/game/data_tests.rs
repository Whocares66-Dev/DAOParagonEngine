use super::Data;
use super::HUMAN_SPACES;
use super::script_test_support::resource;
use super::script_test_support::script_run;
use super::script_test_support::text;
use crate::game::party::tests_support::run_with;
use crate::math::Vec3;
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

/// A host whose placeable type 7's model lists two use-point nodes, `UserPoint01` then `UserPoint02`; no other type
/// has any.
struct TwoUsePoints;

impl Data for TwoUsePoints {
    fn use_points(&self, appearance: i32) -> Vec<Vec3> {
        if appearance == 7 {
            vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)]
        } else {
            Vec::new()
        }
    }
}

/// `GraphicsStructures::Object::GetUsePointNode` (0x00547FA0): an index below the count gives the node at that
/// index, in the order the model lists them (begin + index * 4).
#[test]
fn get_use_point_node_gives_the_node_at_an_index_in_the_list() {
    let points = TwoUsePoints.use_points(7);
    assert_eq!(points.first(), Some(&Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(points.get(1), Some(&Vec3::new(4.0, 5.0, 6.0)));
}

/// 0x00547FA0: an index at or past the count gives no node; the compare is unsigned, so no index wraps onto one.
#[test]
fn get_use_point_node_gives_none_at_or_past_the_count() {
    let points = TwoUsePoints.use_points(7);
    assert_eq!(points.get(2), None);
    assert_eq!(points.get(3), None);
    assert_eq!(points.get(usize::MAX), None);
}

/// 0x00547FA0: a model with no use-point list gives no node for any index, 0 included.
#[test]
fn get_use_point_node_gives_none_where_the_model_has_no_list() {
    let points = TwoUsePoints.use_points(8);
    assert_eq!(points.first(), None);
    assert_eq!(points.get(1), None);
    assert!(HUMAN_SPACES.use_points(7).is_empty());
}

/// GetM2DAColumns run straight on a stack holding `stack`, with table 98 of 7 columns and table 99 of none for
/// tables where `tables`: the command's answer and the stack it leaves.
fn get_m2da_columns(tables: bool, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
    let data = crate::test_support::TableRows::default().columns(98, 7).columns(99, 0);
    let tables = tables.then_some(&data as &dyn Data);
    run_with(&mut World::default(), tables, GET_M2DA_COLUMNS, stack, 0)
}

/// GetM2DAColumns 0x00654AE0 pops the table id (0x00654AF7) and pushes the column count the table found by it
/// answers (its slot +0x10, 0x00654B28), a count of 0 as given; the cell beneath stays. 0x00654B38-0x00654B41: once
/// the count is pushed the command answers success.
#[test]
fn get_m2da_columns_0x00654ae0_pushes_the_tables_column_count() {
    let answer = get_m2da_columns(true, &[Value::Int(5), Value::Int(98)]);
    assert_eq!(answer, (Ok(()), vec![Value::Int(5), Value::Int(7)]));
    assert_eq!(get_m2da_columns(true, &[Value::Int(99)]).1, [Value::Int(0)]);
}

/// 0x00654B1F: no table by that id leaves the answer at 0 (0x00654AF5), which is pushed; no tables at all is the
/// same.
#[test]
fn get_m2da_columns_0x00654ae0_pushes_0_where_no_table_has_the_id() {
    for (tables, id) in [(true, 97), (true, -1), (false, 98)] {
        let answer = get_m2da_columns(tables, &[Value::Int(id)]);
        assert_eq!(answer, (Ok(()), vec![Value::Int(0)]), "{tables} {id}");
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
    assert!(!stack.contains(&Value::Int(7)), "{stack:?}");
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
        match (table, column, row, file) {
            (5, "Label", 2, _) => Some(at_5),
            (-1, "Label", 2, "named") => Some(named),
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
        assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.at_5]);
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
/// nothing. [GETM2DAINT 0x0065456D; GETM2DAFLOAT 0x00654860; GETM2DARESOURCE 0x006541DB, 0x00654230, 0x00654244,
/// 0x00654262, the error -641 at 0x00654211; GETM2DASTRING 0x00653F7B, 0x00653FD0, 0x00653FE4, 0x00654002, the
/// error -639 (0xFFFFFD81) at 0x00653FB1]
#[test]
fn get_m2da_getters_fail_and_push_nothing_where_a_pop_fails() {
    for g in getters() {
        let (answer, stack) = get_m2da_raw(g.command, &[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        // The stack holds the file first (popped last), the table last (popped first).
        for bad in [
            // A table that is no int.
            [text(""), Value::Int(2), text("Label"), text("5")],
            // A column that is no string (4, not an answer any getter's cell gives).
            [text(""), Value::Int(2), Value::Int(4), Value::Int(5)],
            // A row that is no int.
            [text(""), Value::Float(2.0), text("Label"), Value::Int(5)],
            // A file name that is no string.
            [Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)],
        ] {
            let (answer, stack) = get_m2da_raw(g.command, &bad);
            assert!(answer.is_err(), "{}: {bad:?}", g.command);
            assert!(!stack.contains(&g.at_5), "{stack:?}");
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
            ask(cased);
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

/// The row popped is handed to the table's getter as it is, the row's ID. [GETM2DAINT 0x00654658, the getter's slot
/// +0x28; GETM2DAFLOAT 0x0065492A, slot +0x24; GETM2DASTRING 0x00654088, slot +0x20]
#[test]
fn get_m2da_getters_hand_the_row_on_as_popped() {
    for g in getters() {
        let host = OneCell::default();
        get_m2da(g.command, Some(&host), &[Value::Int(5), text("Label"), Value::Int(40)]);
        assert_eq!(host.asked.borrow()[0].2, 40, "{}", g.command);
    }
}

/// The cell is pushed as the getter's type (a resource is no string: StackPushResource 0x00A2D890, cell type 0x60),
/// one value, the four arguments gone and the cell beneath kept, and the command answers success (0), a cell found
/// or not. [GETM2DAINT 0x00654687; GETM2DAFLOAT 0x0065495C, 0x006549A2; GETM2DARESOURCE 0x00654309, 0x00654316,
/// 0x00654382; GETM2DASTRING 0x006540B7, 0x00654123]
#[test]
fn get_m2da_getters_push_the_cell_as_their_type_and_succeed() {
    for g in getters() {
        let found = get_m2da_raw(
            g.command,
            &[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)],
        );
        assert_eq!(found, (Ok(()), vec![Value::Int(1), g.at_5]));
        let none = get_m2da_raw(g.command, &[text(""), Value::Int(2), text("Label"), Value::Int(6)]);
        assert_eq!(none, (Ok(()), vec![g.none]));
    }
}

/// The answer starts empty (0, 0.0, ""), so no table, no row or no column pushes it; with no rules loaded the
/// lookup is skipped, not the push. [GETM2DAINT 0x00654548, 0x0065460E; GETM2DAFLOAT 0x00654807, 0x006548E0;
/// GETM2DARESOURCE 0x00654298, the result constructed empty at 0x006541A4; GETM2DASTRING 0x0065403B, the result
/// constructed empty at 0x00653F44, no rules loaded the `JZ` at 0x0065400F]
#[test]
fn get_m2da_getters_push_the_empty_answer_for_no_table_or_cell() {
    for g in getters() {
        let host = OneCell::default();
        for args in [
            [Value::Int(6), text("Label"), Value::Int(2), text("")],
            [Value::Int(-1), text("Label"), Value::Int(2), text("other")],
            [Value::Int(5), text("Label"), Value::Int(3), text("")],
            [Value::Int(5), text("Name"), Value::Int(2), text("")],
        ] {
            let answer = get_m2da(g.command, Some(&host), &args);
            assert_eq!(answer, [Value::Int(9), g.none.clone()], "{}: {args:?}", g.command);
        }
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

fn get_plot_res_ref(plot: &str) -> (bool, Vec<Value>) {
    plot_command(GET_PLOT_RES_REF, &[text(plot)], true)
}

/// GetPlotResRef 0x0065FD30: 0x0065FD7A pops the one string, 0x0065FDFC pushes one string; the cell beneath stays.
/// 0x0075F070: a plot named by its resref answers its resref (field 3, `GetPlotTemplateResRef` 0x0075C3E0);
/// 0x0075E850 takes the GUID first: a plot named by its GUID answers its resref, not the GUID.
#[test]
fn get_plot_res_ref_0x0065fd30_answers_the_resref_of_a_plot_named_by_resref_or_guid() {
    for name in ["plt_bears", "0123ABCD"] {
        assert_eq!(
            get_plot_res_ref(name),
            (true, vec![Value::Int(7), text("plt_bears")]),
            "{name}"
        );
    }
}

/// 0x0065FDA2: a name no plot has (FindPlot's compares are exact, case included) leaves the empty string, pushed.
/// 0x0065FDB9/0x0065FDC3: with no plot manager the lookup is skipped, not the push: the empty string.
#[test]
fn get_plot_res_ref_0x0065fd30_answers_empty_for_a_plot_not_found_or_no_plots() {
    for name in ["plt_wolves", "PLT_BEARS", "0123abcd"] {
        assert_eq!(get_plot_res_ref(name), (true, vec![Value::Int(7), text("")]), "{name}");
    }
    let no_plots = plot_command(GET_PLOT_RES_REF, &[text("plt_bears")], false);
    assert_eq!(no_plots, (true, vec![Value::Int(7), text("")]));
}

/// 0x0065FD94: an argument that is not a string fails the pop, and the command fails with nothing pushed.
#[test]
fn get_plot_res_ref_0x0065fd30_fails_without_a_string() {
    let (run, stack) = plot_command(GET_PLOT_RES_REF, &[Value::Int(3)], true);
    assert!(!run);
    assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
}

/// GetPlotFlagName(strPlot, nFlag) as a script calls it: the flag pushed first, the plot last.
fn get_plot_flag_name(plot: &str, flag: i32) -> Value {
    let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(flag), text(plot)], true);
    assert!(run);
    let [Value::Int(7), name] = stack.as_slice() else {
        panic!("{stack:?}");
    };
    name.clone()
}

/// GetPlotFlagName 0x0065FFB0: 0x0065FFFA pops the plot string first, 0x00660029 the flag int second; one string is
/// pushed over the cell beneath. 0x0075C600 over FindFlagStruct 0x0075C250: the name of the flag whose id is asked,
/// wherever it is in the list, a defined flag (128 and up) as well as a stored one; FindPlot 0x0075E850: the plot
/// named by its GUID answers as when named by its resref.
#[test]
fn get_plot_flag_name_0x0065ffb0_answers_the_name_of_the_flag_with_that_id() {
    for plot in ["plt_bears", "0123ABCD"] {
        assert_eq!(get_plot_flag_name(plot, 3), text("BEARS_MET"));
        assert_eq!(get_plot_flag_name(plot, 130), text("BEARS_DEAD"));
        assert_eq!(get_plot_flag_name(plot, 7), text("BEARS_FLED"));
    }
}

/// 0x0075C655: a flag id the plot does not list answers "". 0x0075F47E: a plot not found (FindPlot's compares
/// exact, case included) leaves the empty string. 0x0066004D/0x00660057: with no plot manager the lookup is
/// skipped, not the push.
#[test]
fn get_plot_flag_name_0x0065ffb0_answers_empty_for_a_flag_or_plot_not_found() {
    for flag in [4, 0, -1] {
        assert_eq!(get_plot_flag_name("plt_bears", flag), text(""), "{flag}");
    }
    for plot in ["plt_wolves", "PLT_BEARS"] {
        assert_eq!(get_plot_flag_name(plot, 3), text(""), "{plot}");
    }
    let no_plots = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(3), text("plt_bears")], false);
    assert_eq!(no_plots, (true, vec![Value::Int(7), text("")]));
}

/// 0x00660014 (and 0x00660030 to it): a plot that is not a string or a flag that is not an int fails the command
/// with nothing pushed.
#[test]
fn get_plot_flag_name_0x0065ffb0_fails_without_a_string_and_an_int() {
    let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(3), Value::Int(5)], true);
    assert!(!run);
    assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
    let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[text("x"), text("plt_bears")], true);
    assert!(!run);
    assert!(
        !stack.iter().any(|v| *v == text("") || *v == text("BEARS_MET")),
        "{stack:?}"
    );
}

fn get_plot_name(plot: &str) -> (bool, Vec<Value>) {
    plot_command(GET_PLOT_ENTRY_NAME, &[text(plot)], true)
}

/// GetPlotName (GET_PLOT_ENTRY_NAME) 0x00660390: 0x006603DD pops the one string, 0x00660462 pushes one int; the
/// cell beneath stays. 0x00660457: the id of the plot's PlotName (field 0x32D0, `Plots::GetPlotName` 0x0075C430),
/// the plot named by resref; FindPlot 0x0075E850 takes the GUID first: the plot named by its GUID answers the same
/// id.
#[test]
fn get_plot_name_0x00660390_answers_the_plot_names_id_by_resref_or_guid() {
    for name in ["plt_bears", "0123ABCD"] {
        assert_eq!(
            get_plot_name(name),
            (true, vec![Value::Int(7), Value::Int(500)]),
            "{name}"
        );
    }
}

/// 0x0075EDAE: a plot not found (the compares exact, case included) leaves the default LocString, id -1.
/// 0x0066041C/0x00660426: with no plot manager the lookup is skipped, not the push: -1.
#[test]
fn get_plot_name_0x00660390_answers_minus_one_for_a_plot_not_found_or_no_plots() {
    for name in ["plt_wolves", "PLT_BEARS", "0123abcd"] {
        assert_eq!(get_plot_name(name).1[1], Value::Int(-1), "{name}");
    }
    let no_plots = plot_command(GET_PLOT_ENTRY_NAME, &[text("plt_bears")], false);
    assert_eq!(no_plots, (true, vec![Value::Int(7), Value::Int(-1)]));
}

/// 0x006603F7: an argument that is not a string fails the command, nothing pushed.
#[test]
fn get_plot_name_0x00660390_fails_without_a_string() {
    let (run, stack) = plot_command(GET_PLOT_ENTRY_NAME, &[Value::Float(1.0)], true);
    assert!(!run);
    assert!(
        !stack.contains(&Value::Int(500)) && !stack.contains(&Value::Int(-1)),
        "{stack:?}"
    );
}
