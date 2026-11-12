//! Contracts of the console (`DEBUG_ConsoleCommand`, script command 704), through the script machine's public entry point.

mod common;

use paragon_core::Value;
use paragon_core::script_commands::DEBUG_CONSOLE_COMMAND;
use std::sync::Arc;

fn run(line: &str) -> (String, Vec<u32>) {
    let (mut world, _) = common::world();
    let hero = world.hero();
    let stack = common::call(
        &mut world,
        hero,
        DEBUG_CONSOLE_COMMAND,
        &[Value::String(Arc::from(line))],
    );
    let Some(Value::String(answer)) = stack.first() else {
        panic!("no answer: {stack:?}");
    };
    (answer.to_string(), world.recipes.iter().map(|&r| r as u32).collect())
}

/// Console::ExecuteCommand 0x008425C0: the command word starts at the first character that is not a space, tab or
/// newline (0x0084264A) and ends at the next one (0x0084265E); the argument starts at the first character after the word
/// that is not whitespace (0x008426AF) and runs to the line's end, "" where the word ends the line (0x008426A0) or only
/// whitespace follows (0x008426B7).
#[test]
fn console_execute_0x008425c0_splits_the_word_and_its_argument_at_whitespace_runs() {
    assert_eq!(run(" \t addrecipe  \n 12"), ("Added recipe 12".into(), vec![12]));
    assert_eq!(run("AddRecipe 12"), ("Added recipe 12".into(), vec![12]));
    assert_eq!(run("addrecipe").0, "AddRecipe [recipe ID]");
    assert_eq!(run("addrecipe   ").0, "AddRecipe [recipe ID]");
    assert_eq!(run("runscript\t\tfoo").0, "Failure: No such script");
}

/// 0x008425C0: the registered command's answer is the console's result (0x00842745), printed unless the flag is set (0x008428B5, here
/// logged: the result string's inline or heap buffer, 0x00842848, is not a thing in Rust); an empty line answers "" (0x00842608); an unknown command answers the error with the line as given, and
/// a command nested in brackets (quiet, 0x00842762) that is unknown answers "".
#[test]
fn console_execute_0x008425c0_answers_an_unknown_command_with_the_given_line() {
    assert_eq!(run("").0, "");
    assert_eq!(run("nosuch  a b").0, "ERROR: Cannot execute function \"nosuch  a b\"");
    assert_eq!(run("[nosuch] x").0, "ERROR: Cannot execute function \"[nosuch] x\"");
}

/// Console::ExpandNestedCommands 0x00841660, called by 0x008425C0 at 0x0084261F: each `[command]` is run and replaced by its
/// answer, between spaces, before the line is parsed. The line stays as given in the error text.
#[test]
fn expand_nested_commands_0x00841660_runs_a_bracketed_command_and_splices_its_answer() {
    // "addrecipe [addrecipe 7]": the inner learns 7 and answers "Added recipe 7", which is the outer's argument.
    let (answer, recipes) = run("addrecipe [addrecipe 7]");
    assert_eq!(recipes.first(), Some(&7));
    assert_eq!(answer, format!("Added recipe {}", recipes[1]));
    // A bracket with no closing one is left as it is (0x008417FF).
    assert_eq!(run("addrecipe 5 [").1, vec![5]);
    // A line starting "trace" is not expanded (0x00840FB0), and one trailing newline is cut (0x00841727).
    assert_eq!(
        run("trace [addrecipe 7]").0,
        "ERROR: Cannot execute function \"trace [addrecipe 7]\""
    );
    assert_eq!(run("addrecipe 3\n"), ("Added recipe 3".into(), vec![3]));
}

/// Console::ExpandNestedCommands 0x00841660, its scan and its string reads. A line is empty (0x008416CC) or not; a `trace` line is not
/// scanned (0x008416DC); the scan reads each char (0x00841793, 0x0084179E, 0x008417C1 for `[`, 0x008417C9 and 0x008417D5 for the
/// closing search, 0x008417F8 for `]`, 0x008417FF and 0x008419BD for the loops) and a pair's inner text runs when it is not empty
/// (0x008418FE). The last char of the result, a carriage return (0x00841727, 0x00841A62) or a newline (0x0084174D, 0x00841A89), is
/// cut once; reading it from an empty result (0x00841705, 0x0084172B, 0x00841A40, 0x00841A66) and the inline or heap buffer choices
/// (0x0084170A, 0x00841719, 0x00841730, 0x0084173F, 0x008417A4, 0x008417DB, 0x00841A45, 0x00841A54, 0x00841A6D, 0x00841A7C) are the
/// exe's string layout, which Rust's strings do not have.
/// The inner command runs through the console's Execute at 0x0084191B, and the result's last char is cut at 0x00841A98.
#[test]
fn expand_nested_commands_0x00841660_cuts_one_trailing_cr_or_lf_and_runs_an_inner_command_once() {
    assert_eq!(run("refreshmoduleresources\r").0, "Module Resources Refreshed");
    assert_eq!(run("addrecipe 4\r\n"), ("Added recipe 4".into(), vec![4]));
    assert_eq!(run("nosuch\r\n").0, "ERROR: Cannot execute function \"nosuch\r\n\"");
    // An inner command with nothing in it runs nothing and appends nothing (0x008418FE).
    assert_eq!(run("addrecipe []").1, Vec::<u32>::new());
    // Text after the pair is kept (the tail after 0x008419BD): the inner command ran once, first.
    let (_, recipes) = run("addrecipe [addrecipe 2] tail");
    assert_eq!(recipes.first(), Some(&2));
}
