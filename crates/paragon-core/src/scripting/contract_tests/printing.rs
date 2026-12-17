//! The script command's requirements of the printing and logging commands: PrintToLog (0x00668820), PrintToLogWindow
//! (0x0064E370; the client's 0x006D4230 the same body), SendGameEventToRunDB (0x0064E4E0) and Probe (0x0064E8B0).

use super::*;
use crate::scripting::commands::names::{PRINT_TO_LOG, PRINT_TO_LOG_WINDOW, PROBE, SEND_GAME_EVENT_RUN_DATABASE};
use crate::world::game::SCRIPT_LOG_CHANNEL;

/// When a script calls PrintToLog with a string, the script command shall immediately write it once on the Script
/// channel and pop its one cell, the cell beneath kept. [PRINTTOLOG 0x00668820: `PUSH 0x14` at 0x00668869, LogNoFlush
/// at 0x0066887B, StackPopCells(1) at 0x0066888B]
#[test]
fn print_to_log_writes_the_string_on_the_script_channel() {
    let ran = call(&mut world(), OBJECT_INVALID, PRINT_TO_LOG, &[st("hello"), I(7)]);
    assert!(ran.ok(), "{ran:?}");
    assert_eq!(ran.stack, [I(7)]);
    assert_eq!(ran.printed, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
}

/// If PrintToLog's top cell is not a string or there is none, then the script command shall immediately end the run,
/// writing nothing. [PRINTTOLOG 0x00668820: StackPeekString at 0x0066882E, -639 at 0x00668837]
#[test]
fn print_to_log_without_a_string_ends_the_run_writing_nothing() {
    for (case, cells) in [("an int", vec![I(3), I(7)]), ("no cell", vec![])] {
        let ran = call_counted(&mut world(), OBJECT_INVALID, PRINT_TO_LOG, 1, &cells);
        assert!(!ran.ok(), "{case}");
        assert!(ran.printed.is_empty(), "{case}: {:?}", ran.printed);
    }
}

/// A call of PrintToLogWindow: its count, its cells (the first on top), and the cells left.
struct Window {
    case: &'static str,
    count: u8,
    cells: Vec<Value>,
    left: Vec<Value>,
}

/// When a script calls PrintToLogWindow, the script command shall immediately pop the text and, for a count of 2 or
/// more alone, the prefix under it. [PRINTTOLOGWINDOW 0x0064E370: `CMP argcount,2 / JL` at 0x0064E3D6; 0x006D4230:
/// 0x006D4292..0x006D42A2; ExecuteCommand 0x0064DD60 hands the count, 0x0064DD79..0x0064DD7D]
#[test]
fn print_to_log_window_pops_the_prefix_only_for_two_arguments() {
    let cases = vec![
        Window {
            case: "one argument",
            count: 1,
            cells: vec![st("text"), st("prefix")],
            left: vec![st("prefix")],
        },
        Window {
            case: "one argument over an int",
            count: 1,
            cells: vec![st("hello"), I(7)],
            left: vec![I(7)],
        },
        Window {
            case: "two arguments",
            count: 2,
            cells: vec![st("hello"), st("prefix"), I(3)],
            left: vec![I(3)],
        },
    ];
    for Window {
        case,
        count,
        cells,
        left,
    } in cases
    {
        let ran = call_counted(&mut world(), OBJECT_INVALID, PRINT_TO_LOG_WINDOW, count, &cells);
        assert!(ran.ok(), "{case}: {ran:?}");
        assert_eq!(ran.stack, left, "{case}");
        assert_eq!(ran.printed.len(), 1, "{case}: the text alone, {:?}", ran.printed);
        assert_eq!(Some(&ran.printed[0][..]), text_of(&cells[0]), "{case}");
    }
}

/// If a pop of PrintToLogWindow fails, then the script command shall immediately end the run, printing nothing.
/// [PRINTTOLOGWINDOW 0x0064E370; 0x006D4230: `JZ` at 0x006D4287, the `JNZ` at 0x006D42B6, -639 at 0x006D42DC]
#[test]
fn print_to_log_window_with_a_failed_pop_ends_the_run() {
    #[rustfmt::skip]
    let cases = [
        ("the text an int, at two", 2, vec![I(7), st("prefix")]),
        ("the text an int, at one", 1, vec![I(7)]),
        ("the prefix an int, at two", 2, vec![st("hello"), I(1)]),
    ];
    for (case, count, cells) in cases {
        let ran = call_counted(&mut world(), OBJECT_INVALID, PRINT_TO_LOG_WINDOW, count, &cells);
        assert!(!ran.ok(), "{case}");
        assert!(ran.printed.is_empty(), "{case}: {:?}", ran.printed);
    }
}

/// When a script calls SendGameEventToRunDB, the script command shall immediately pop an int, two objects, two ints and
/// two strings, a third string at a count of 8 alone, each of its type or the run ends. [SENDGAMEEVENTTORUNDB
/// 0x0064E4E0: `CMP argcount,8 / JL` at 0x0064E64D; the error exit 0x0064E6E9]
#[test]
fn send_game_event_to_run_db_pops_seven_or_eight_cells_by_type() {
    let seven = vec![I(5), O(4), O(3), I(2), I(1), st("a"), st("b")];
    #[rustfmt::skip]
    let cases = [
        ("seven", 7, [seven.clone(), vec![I(99)]].concat(), true),
        ("eight", 8, [seven.clone(), vec![st("c"), I(99)]].concat(), true),
        ("a string where the first int goes", 7, [vec![st("not an int")], seven[1..].to_vec()].concat(), false),
    ];
    for (case, count, cells, runs) in cases {
        let ran = call_counted(
            &mut world(),
            OBJECT_INVALID,
            SEND_GAME_EVENT_RUN_DATABASE,
            count,
            &cells,
        );
        assert_eq!(ran.ok(), runs, "{case}: {ran:?}");
        if runs {
            assert_eq!(ran.stack, [I(99)], "{case}: the cell below kept");
        }
    }
}

/// When a script calls Probe, the script command shall immediately pop the string and the float and write nothing.
/// [PROBE 0x0064E8B0: 0x0064E8F0]
#[test]
fn probe_pops_and_writes_nothing() {
    let ran = call(&mut world(), OBJECT_INVALID, PROBE, &[st("x"), F(1.5)]);
    assert!(ran.ok(), "{ran:?}");
    assert!(ran.stack.is_empty());
    assert!(ran.printed.is_empty(), "{:?}", ran.printed);
}

/// IgnoreString (0x0064E450) pops one string without printing, independent of the count.
#[test]
fn ignored_string_rejects_integer_silently() {
    use crate::scripting::commands::names::{SEND_TO_RUN_DATABASE, SET_LOAD_IMAGE, WARNING};
    for command in [SEND_TO_RUN_DATABASE, SET_LOAD_IMAGE, WARNING] {
        for cells in [&[I(3)][..], &[]] {
            let ran = call_counted(&mut world(), OBJECT_INVALID, command, 1, cells);
            assert!(!ran.ok() && ran.printed.is_empty(), "{command}: {ran:?}");
        }
        let ran = call_counted(&mut world(), OBJECT_INVALID, command, 0, &[st("ignored"), I(7)]);
        assert!(ran.ok() && ran.printed.is_empty(), "{command}: {ran:?}");
        assert_eq!(ran.stack, [I(7)]);
    }
}
