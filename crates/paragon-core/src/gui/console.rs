//! The console's commands (`DEBUG_ConsoleCommand`).

use crate::game::Game;
use crate::gui::RUNSCRIPT_VAR;
use crate::scripting::machine::Machine;

/// The console's Execute (slot 4, 0x008425C0, the console 0x008445D0; DAOLib dev/script_commands/actionsys.md,
/// DEBUG_ConsoleCommand, read 2026-10-29 by lib-agent-2) with the flag 0 (0x0064E990): `console_execute`.
pub(crate) fn console_command(game: &mut Game<'_>, line: &str) -> Result<String, String> {
    console_execute(game, line, false)
}

/// `ExpandNestedCommands` (0x00841660, called at 0x0084261F): the line with each `[command]` replaced by its
/// answer. A line starting `trace` (0x00840FB0 against 0x00B2B110, case-sensitive) is not expanded. Else each `[`
/// (0x008417C1) with a `]` after it (0x008417F8) gives the text before it, a space (0x00AF0CA4), and, when the
/// command inside, itself expanded (0x008418DC), is not empty, its answer (the console's Execute with the flag 1,
/// 0x0084191B) and a space; the text after the last `]` follows. One trailing carriage return or newline is cut
/// (0x00841727, 0x0084174D, 0x00841A62, 0x00841A89; the cut itself 0x00841A98). A `[` with no `]` after it ends the
/// scan (0x008417FF). Not done: the exe's scan for `]` is never moved back to the next `[` after a pair (0x008419B6
/// keeps EBX), so a line with a `]` before a `[` or with a second pair makes it loop for ever; here the scan goes
/// on past each pair.
fn expand_nested_commands(game: &mut Game<'_>, text: &str) -> Result<String, String> {
    let mut result = String::new();
    if text.is_empty() {
        return Ok(result);
    }
    if text.starts_with("trace") {
        result.push_str(text);
    } else {
        let mut start = 0;
        let mut at = 0;
        while let Some(open) = text[at..].find('[').map(|k| at + k) {
            let Some(close) = text[open..].find(']').map(|k| open + k) else {
                break;
            };
            result.push_str(&text[start..open]);
            result.push(' ');
            let inner = expand_nested_commands(game, &text[open + 1..close])?;
            if !inner.is_empty() {
                result.push_str(&console_execute(game, &inner, true)?);
                result.push(' ');
            }
            start = close + 1;
            at = start;
        }
        result.push_str(&text[start..]);
    }
    if result.ends_with(['\r', '\n']) {
        result.pop();
    }
    Ok(result)
}

/// The console's Execute (slot 4, 0x008425C0; the flag is the second argument, set for a nested command): an empty
/// line answers ""; otherwise the line is expanded (`expand_nested_commands`), the command word runs from the first
/// character that is not a space, tab or newline (0x00AF029C; 0x0084264A) to the next one (0x0084265E), and the
/// text after the whitespace that follows the word (0x008426AF), to the line's end, is its argument, "" when
/// nothing but whitespace follows. A line of only whitespace makes the exe's `substr` throw (0x00842678): `Err`
/// here. The word is lower-cased and looked up among the registered ones, which the shipped exe has three of
/// (`RegisterConsoleCommand` 0x00844920's call sites): `refreshmoduleresources`, `addrecipe` and `runscript`. Any
/// other answers `ERROR: Cannot execute function "<the line as given>"` (0x00B2B128 and 0x00B2B16C, joined at
/// 0x008427D4), or "" with the flag set (0x00842762). With the flag 0 the console prints the answer (its slot 12,
/// 0x008428B5): there is no console here, so it is logged.
fn console_execute(game: &mut Game<'_>, line: &str, quiet: bool) -> Result<String, String> {
    const SPACE: [char; 3] = [' ', '\t', '\n'];
    if line.is_empty() {
        return Ok(String::new());
    }
    let expanded = expand_nested_commands(game, line)?;
    let Some(first) = expanded.find(|c| !SPACE.contains(&c)) else {
        return Err("console: the line is only whitespace (std::out_of_range at 0x00842678)".to_owned());
    };
    let end = expanded[first..].find(SPACE).map_or(expanded.len(), |k| first + k);
    let word = &expanded[first..end];
    let rest = expanded[end..]
        .find(|c| !SPACE.contains(&c))
        .map_or("", |k| &expanded[end + k..]);
    let answer = match word.to_ascii_lowercase().as_str() {
        // 0x00616A90: answers its line. The module's resources are not cached here (the host reads the install's on
        // each load), so there is nothing to refresh [I: the refresh itself was not read].
        "refreshmoduleresources" => "Module Resources Refreshed".to_owned(),
        // 0x00616C70: the answer is first the usage; with a non-empty argument (0x004C0E80) and the party's
        // inventory (party +0x20C) the argument's int (ForScript_StringToInt) is learnt (`Inventory::LearnRecipe`
        // 0x007408B0: appended unless known) and the answer is "Added recipe %d".
        "addrecipe" => {
            if rest.is_empty() || game.world.get(game.world.party()).is_none() {
                "AddRecipe [recipe ID]".to_owned()
            } else {
                let id = crate::scripting::strings::wcstol(rest);
                let party = game.world.party();
                crate::game::crafting::learn_recipe(game.world, party, id);
                format!("Added recipe {id}")
            }
        }
        // 0x006D8130 (read here, GOG): the script is the argument up to its first whitespace; "<it>.ncs" not found
        // (Resources::Find 0x004C5E40 at 0x006D8277) answers "Failure: No such script" (0x00B11444); else it is run
        // at once (`CVirtualMachine::RunScript` 0x00A31E70 at 0x006D8409) on the controlled creature
        // (`[[app+0xD0]+0x5C]`, valid when not -1), with no event, and the answer is "Success" (0x00ADE42C)
        // whatever the run did. With no module (0x005D4FC0) it answers "FAILURE" (0x00B03B0C), which a running
        // script never meets. Before the run, the text after the script's name is written to the module's local
        // string `RUNSCRIPT_VAR` (`ForScript_SetLocalString` 0x00703E30 at 0x006D83ED, on the module's table
        // +0x394): the argument from the first character that is not whitespace (0x004C10C0 at 0x006D8356) after
        // the name's end, to the argument's end (0x006D8371), "" (0x00ADEF14 at 0x006D839A) where there is none;
        // with no whitespace in the argument the search starts at 0 (0x006D833F), so the text is the whole
        // argument, the name itself. The write's create flag is 0 (0x006D83D1; `FindOrCreateVariable` 0x00703BF0
        // adds a record only with it set), so only a module that already has the variable takes it, marked changed
        // (the flag 1 at 0x006D83CF, the record's +0x10).
        "runscript" => {
            let name_end = rest.find(SPACE);
            let name = &rest[..name_end.unwrap_or(rest.len())];
            let from = name_end.unwrap_or(0);
            let text = rest[from..]
                .find(|c| !SPACE.contains(&c))
                .map_or("", |k| &rest[from + k..]);
            let caller = crate::game::party::selection::controlled(game.world.party_state());
            let found = game.scripts.as_deref_mut().and_then(|scripts| scripts.load(name));
            match found {
                None => "Failure: No such script".to_owned(),
                Some(script) => {
                    let module = game.world.module();
                    if let Some(module) = game
                        .world
                        .script_state_mut(module)
                        .filter(|module| module.locals.strings.contains_key(RUNSCRIPT_VAR))
                    {
                        module.locals.strings.insert(RUNSCRIPT_VAR.to_owned(), text.to_owned());
                    }
                    let result = crate::scripting::delivery::nested(game, None, |inner| {
                        let mut machine = Machine::default();
                        // OBJECT_SELF is valid where there is a controlled creature (`objectId != -1`, RunScript's third
                        // argument at 0x006D8409), which is the machine's own answer for a caller.
                        machine.caller = caller;
                        // Under the name as the line gave it: `RunScript` (0x00A31E70, the CALL at 0x006D8409) hands
                        // `LoadScript` (0x00A2DC10) that string, which it keeps as the running script's name.
                        machine.run_as(&script, name, inner)
                    });
                    if let Err(e) = result {
                        game.note(format!("runscript {name}: {e}"));
                    }
                    "Success".to_owned()
                }
            }
        }
        _ if quiet => String::new(),
        _ => format!("ERROR: Cannot execute function \"{line}\""),
    };
    if !quiet {
        game.print(format!("console: {line}: {answer}"));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::{RUNSCRIPT_VAR, console_command};
    use crate::scripting::commands::names::{
        DEBUG_CONSOLE_COMMAND, GET_LOCAL_STRING, GET_MODULE, PRINT_OBJECT, PRINT_STRING,
    };
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::script_variables::LocalKind;
    use std::sync::Arc;

    fn text(s: &str) -> Op {
        Op::Const(Value::String(Arc::from(s)))
    }

    /// The one script there is, `echo`: it prints the module's local string RUNSCRIPT_VAR as it reads it, then the
    /// object it runs on.
    struct Echo;

    impl crate::scripting::events::Scripts for Echo {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "echo").then(|| {
                Arc::new(Script::assemble(
                    "echo",
                    vec![
                        Op::Const(Value::Int(0)),
                        text(RUNSCRIPT_VAR),
                        Op::Action {
                            command: GET_MODULE,
                            args: 0,
                        },
                        Op::Action {
                            command: GET_LOCAL_STRING,
                            args: 2,
                        },
                        Op::Action {
                            command: PRINT_STRING,
                            args: 2,
                        },
                        Op::Const(Value::Int(0)),
                        Op::SelfObject,
                        Op::Action {
                            command: PRINT_OBJECT,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ))
            })
        }
    }

    /// A world whose module has RUNSCRIPT_VAR as its template declares it, holding "old".
    fn world_with_the_variable() -> World {
        let mut world = World::default();
        let module = world.module();
        world
            .script_state_mut(module)
            .unwrap()
            .locals
            .strings
            .declare(RUNSCRIPT_VAR.to_owned(), "old".to_owned());
        world
    }

    /// The line given to DEBUG_ConsoleCommand by a script: the answer, and what `echo` printed (none where it did not
    /// run).
    fn console(world: &mut World, line: &str) -> (String, Vec<String>) {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                text(line),
                Op::Action {
                    command: DEBUG_CONSOLE_COMMAND,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut echo = Echo;
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.scripts = Some(&mut echo);
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        let Some(Value::String(answer)) = machine.stack().first() else {
            panic!("no answer: {:?}", machine.stack());
        };
        let mut log = functions.game.take_printed();
        // The console's own line of the answer is the last.
        log.pop();
        (answer.to_string(), log)
    }

    fn variable(world: &World) -> Option<String> {
        world
            .script_state(world.module())
            .unwrap()
            .locals
            .strings
            .get(RUNSCRIPT_VAR)
            .cloned()
    }

    /// 0x006D8130: the script's name is the argument up to its first space, tab or newline (0x004C1090 with 0x00AF029C
    /// at 0x006D8204, the substr at 0x006D821C), the whole argument with none (0x006D8246).
    #[test]
    fn command_run_script_0x006d8130_names_the_script_by_the_argument_up_to_its_first_whitespace() {
        let mut world = World::default();
        for line in [
            "runscript echo",
            "runscript echo more",
            "runscript echo\tmore",
            "runscript echo\nmore",
        ] {
            let (answer, log) = console(&mut world, line);
            assert_eq!(answer, "Success", "{line:?}");
            assert_eq!(log.len(), 2, "{line:?}");
        }
        // Anything else before the whitespace is part of the name.
        assert_eq!(
            console(&mut world, "runscript echo.ncs more").0,
            "Failure: No such script"
        );
        assert_eq!(console(&mut world, "runscript echo,more").0, "Failure: No such script");
    }

    /// 0x006D8130: "<name>.ncs" not found (0x006D8277) answers "Failure: No such script" (0x00B11444 at 0x006D82BB)
    /// before the write and the run: nothing runs and the module's variable keeps its value, unchanged.
    #[test]
    fn command_run_script_0x006d8130_answers_no_such_script_and_writes_nothing() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, "runscript howl at the moon");
        assert_eq!(answer, "Failure: No such script");
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(variable(&world).as_deref(), Some("old"));
        let module = world.script_state(world.module()).unwrap();
        assert!(!module.locals.is_changed(LocalKind::Text, RUNSCRIPT_VAR));
    }

    /// 0x006D8130: the script found is run at once (0x006D8409) on the controlled creature ([[app+0xD0]+0x5C],
    /// 0x006D83B4) and the answer is "Success" (0x00ADE42C at 0x006D8458).
    #[test]
    fn command_run_script_0x006d8130_runs_the_script_on_the_controlled_creature_and_answers_success() {
        let mut world = World::default();
        let controlled = crate::game::party::selection::controlled(world.party_state());
        assert_ne!(controlled, OBJECT_INVALID);
        let (answer, log) = console(&mut world, "runscript echo");
        assert_eq!(answer, "Success");
        assert_eq!(log.last(), Some(&format!("{controlled:x}")));
    }

    /// The text runscript (0x006D8130) writes to the module's RUNSCRIPT_VAR (key {0, 0xF}) before the run (0x006D83ED,
    /// then 0x006D8409), which the script reads.
    #[test]
    fn command_run_script_0x006d8130_sets_runscript_var_to_the_text_after_the_name_before_the_run() {
        let cases = [
            // The argument from the first character that is not whitespace after the name (0x004C10C0 at 0x006D8356)
            // to the argument's end (0x006D8371).
            (
                "the text after the name",
                "runscript echo \t\n 12  gold\tcoins ",
                "12  gold\tcoins ",
            ),
            // With only whitespace after the name the text is "" (0x00ADEF14 at 0x006D839A, from 0x006D835E).
            ("empty when only whitespace follows the name", "runscript echo \t ", ""),
            // With no whitespace in the argument the search for the text starts at 0 (`XOR ESI,ESI` at 0x006D833F),
            // so the text is the whole argument, the script's name.
            ("the name when the argument has no whitespace", "runscript echo", "echo"),
            // Console::ExecuteCommand 0x008425C0: the argument is the line from the first character after the word
            // that is not whitespace (0x008426AF) to its end (the substr at 0x008426D0): the whitespace inside it and
            // after it is kept, so runscript's text after the name is "a\tb ".
            (
                "the console keeps the argument's whitespace after its start",
                " \t runscript \t echo  a\tb ",
                "a\tb ",
            ),
        ];
        for (case, line, text) in cases {
            let mut world = world_with_the_variable();
            let (answer, log) = console(&mut world, line);
            assert_eq!(answer, "Success", "{case}");
            assert_eq!(log[0], text, "{case}");
            assert_eq!(variable(&world).as_deref(), Some(text), "{case}");
        }
    }

    /// 0x006D8130 with `FindOrCreateVariable` 0x00703BF0: the write's create flag is 0 (0x006D83D1), so a module
    /// without the variable stays without it, the script running all the same; one that has it takes the text marked
    /// changed (the flag 1 at 0x006D83CF, the record's +0x10 at 0x00703E5C).
    #[test]
    fn command_run_script_0x006d8130_writes_runscript_var_only_where_the_module_has_it_and_marks_it_changed() {
        let mut world = World::default();
        let (answer, log) = console(&mut world, "runscript echo 12");
        assert_eq!(answer, "Success");
        assert_eq!(log[0], "");
        assert_eq!(variable(&world), None);

        let mut world = world_with_the_variable();
        let module = world.module();
        assert!(
            !world
                .script_state(module)
                .unwrap()
                .locals
                .is_changed(LocalKind::Text, RUNSCRIPT_VAR)
        );
        assert_eq!(console(&mut world, "runscript echo 12").0, "Success");
        assert_eq!(variable(&world).as_deref(), Some("12"));
        assert!(
            world
                .script_state(module)
                .unwrap()
                .locals
                .is_changed(LocalKind::Text, RUNSCRIPT_VAR)
        );
    }

    /// Console::ExecuteCommand 0x008425C0: a line that is not empty (0x00842602) but is only spaces, tabs and newlines
    /// once expanded has no word: the search at 0x0084264A finds none and the substr at 0x00842678 throws, so nothing
    /// runs and no answer is given.
    #[test]
    fn console_execute_0x008425c0_fails_on_a_line_of_only_whitespace() {
        let mut world = World::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        for line in [" ", " \t\n ", "\n"] {
            assert!(console_command(&mut f.game, line).is_err(), "{line:?}");
        }
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
        assert!(f.game.world.party_recipes().is_empty());
    }

    /// Console::ExecuteCommand 0x008425C0 under ExpandNestedCommands (0x00841660, the flag 1 at 0x0084191B): an unknown
    /// nested command answers "" (0x00842755, the jump at 0x00842762), not the error, so nothing of it reaches the
    /// outer command's argument. "addrecipe [nosuch]5" expands to "addrecipe   5" and learns 5.
    #[test]
    fn console_execute_0x008425c0_answers_an_unknown_nested_command_with_nothing() {
        let mut world = World::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        assert_eq!(
            console_command(&mut f.game, "addrecipe [nosuch]5").unwrap(),
            "Added recipe 5"
        );
        assert_eq!(f.game.world.party_recipes(), [5]);
    }

    /// Console::ExecuteCommand 0x008425C0: with the flag clear the answer is printed (PrintAt, slot +0x30, at
    /// 0x0084287C for an unknown word and 0x008428D2 for a registered one; logged here, under the line as given); a
    /// nested command, run with the flag set, prints nothing (0x008428B5, 0x00842762).
    #[test]
    fn console_execute_0x008425c0_prints_only_the_unflagged_answer() {
        let mut world = World::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        // One bracket pair per line. The exe reuses the first closing bracket on a second pair.
        for line in [
            "refreshmoduleresources [refreshmoduleresources]",
            "refreshmoduleresources [nosuch]",
        ] {
            assert_eq!(
                console_command(&mut f.game, line).unwrap(),
                "Module Resources Refreshed"
            );
            assert_eq!(
                f.game.take_printed(),
                [format!("console: {line}: Module Resources Refreshed")]
            );
        }
        assert_eq!(
            console_command(&mut f.game, "nosuch").unwrap(),
            "ERROR: Cannot execute function \"nosuch\""
        );
        assert_eq!(
            f.game.printed(),
            ["console: nosuch: ERROR: Cannot execute function \"nosuch\""]
        );
    }

    /// The line given to `DEBUG_ConsoleCommand` (script command 704) by the hero of the test world: the answer and the
    /// party's recipes.
    fn run(line: &str) -> (String, Vec<u32>) {
        let (mut world, _) = crate::test_support::world();
        let hero = world.hero();
        let stack = crate::test_support::call(
            &mut world,
            hero,
            DEBUG_CONSOLE_COMMAND,
            &[Value::String(Arc::from(line))],
        );
        let Some(Value::String(answer)) = stack.first() else {
            panic!("no answer: {stack:?}");
        };
        (
            answer.to_string(),
            world.party_recipes().iter().map(|&r| r as u32).collect(),
        )
    }

    /// The command's script run with `cells` pushed under it (the first on top): whether the run failed, and the stack
    /// left.
    fn run_with(world: &mut World, cells: &[Value]) -> (bool, Vec<Value>) {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: DEBUG_CONSOLE_COMMAND,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let failed = machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .is_err();
        (failed, machine.stack().to_vec())
    }

    /// DEBUG_ConsoleCommand 0x0064E990: the line is popped by StackPopString (0x0064E9E7); a cell that is no string, or
    /// none, fails the command with -639 (0x0064E9EE..0x0064EA13) before the console is called: nothing runs, no answer
    /// is pushed.
    #[test]
    fn console_command_0x0064e990_fails_on_a_cell_that_is_no_string() {
        let (mut world, _) = crate::test_support::world();
        let (failed, stack) = run_with(&mut world, &[Value::Int(12)]);
        assert!(failed);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        assert!(world.party_recipes().is_empty());
        let (failed, stack) = run_with(&mut world, &[]);
        assert!(failed);
        assert!(stack.is_empty(), "{stack:?}");
    }

    /// DEBUG_ConsoleCommand 0x0064E990: Execute's answer is pushed as the command's one result (StackPushString at
    /// 0x0064EA3E), the line's own cell gone; the flag is 0 (0x0064EA1F), so an unknown command answers its error.
    #[test]
    fn console_command_0x0064e990_pushes_the_consoles_answer() {
        let (mut world, _) = crate::test_support::world();
        let (failed, stack) = run_with(&mut world, &[Value::String(Arc::from("refreshmoduleresources"))]);
        assert!(!failed);
        assert_eq!(stack, [Value::String(Arc::from("Module Resources Refreshed"))]);
        let (_, stack) = run_with(&mut world, &[Value::String(Arc::from(""))]);
        assert_eq!(stack, [Value::String(Arc::from(""))]);
        let (_, stack) = run_with(&mut world, &[Value::String(Arc::from("nosuch a"))]);
        assert_eq!(
            stack,
            [Value::String(Arc::from("ERROR: Cannot execute function \"nosuch a\""))]
        );
    }

    /// DEBUG_ConsoleCommand (0x0064E990) forwards the line to ExecuteCommand (0x008425C0).
    /// Whitespace delimits the word, lookup ignores ASCII case and errors quote the original line.
    #[test]
    fn console_command_returns_the_answer_and_applies_the_line_once() {
        for (line, answer, learned) in [
            ("addrecipe 12", "Added recipe 12", Some(12)),
            ("AddRecipe 7", "Added recipe 7", Some(7)),
            (" \t addrecipe  \n 12", "Added recipe 12", Some(12)),
            ("AddRecipe 12", "Added recipe 12", Some(12)),
            ("addrecipe", "AddRecipe [recipe ID]", None),
            ("addrecipe   ", "AddRecipe [recipe ID]", None),
            ("runscript\t\tfoo", "Failure: No such script", None),
            ("", "", None),
            ("nosuch 12", "ERROR: Cannot execute function \"nosuch 12\"", None),
            ("nosuch  a b", "ERROR: Cannot execute function \"nosuch  a b\"", None),
            ("[nosuch] x", "ERROR: Cannot execute function \"[nosuch] x\"", None),
        ] {
            let (result, recipes) = run(line);
            assert_eq!(result, answer, "{line:?}");
            assert_eq!(recipes, learned.as_slice(), "{line:?}");
        }
    }

    /// ExpandNestedCommands (0x00841660) inserts the answer between spaces. The inner command
    /// learns its recipe first, then AddRecipe (0x00616C70) parses "Added recipe ..." as zero
    /// (WideToLongSigned, 0x004C0950). A trace line bypasses expansion (0x00840FB0).
    #[test]
    fn nested_commands_run_before_the_outer_command_unless_tracing() {
        for (line, answer, recipes) in [
            ("addrecipe [addrecipe 7]", "Added recipe 0", &[7, 0][..]),
            ("addrecipe [addrecipe 2] tail", "Added recipe 0", &[2, 0]),
            ("addrecipe []", "AddRecipe [recipe ID]", &[]),
            ("addrecipe 5 [", "Added recipe 5", &[5]),
            (
                "trace [addrecipe 7]",
                "ERROR: Cannot execute function \"trace [addrecipe 7]\"",
                &[],
            ),
            ("refreshmoduleresources\r", "Module Resources Refreshed", &[]),
            ("addrecipe 3\n", "Added recipe 3", &[3]),
            ("addrecipe 4\r\n", "Added recipe 4", &[4]),
            ("nosuch\r\n", "ERROR: Cannot execute function \"nosuch\r\n\"", &[]),
        ] {
            let (result, learned) = run(line);
            assert_eq!(result, answer, "{line:?}");
            assert_eq!(learned, recipes, "{line:?}");
        }
        // Echo reads the stored argument verbatim, so cutting *both* characters would be observable.
        let mut world = world_with_the_variable();
        assert_eq!(console(&mut world, "runscript echo tail\r\n").1[0], "tail\r");
    }

    /// `Console::Command_RunScript` (`0x006D8130`) discards `RunScript`'s result and unconditionally answers
    /// `"Success"`, so a target script VM error does not abort the calling script.
    #[test]
    fn command_run_script_0x006d8130_answers_success_when_target_script_errors() {
        use crate::scripting::machine::Pair;

        struct Boom;

        impl crate::scripting::events::Scripts for Boom {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == "boom").then(|| {
                    Arc::new(Script::assemble(
                        "boom",
                        vec![
                            Op::Const(Value::Int(1)),
                            Op::Const(Value::Int(0)),
                            Op::Div(Pair::IntInt),
                            Op::Retn,
                        ],
                    ))
                })
            }
        }

        let mut world = World::default();
        let caller_script = Arc::new(Script::assemble(
            "caller",
            vec![
                text("runscript boom"),
                Op::Action {
                    command: DEBUG_CONSOLE_COMMAND,
                    args: 1,
                },
                Op::Const(Value::Int(99)),
                Op::Retn,
            ],
        ));
        let mut boom = Boom;
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut boom);
        let mut machine = Machine::default();
        machine.run(&caller_script, &mut functions).unwrap();
        assert_eq!(machine.stack(), [Value::String(Arc::from("Success")), Value::Int(99)]);
        // The failed run is a diagnostic, kept by the world apart from the print log, which holds the console's answer.
        assert_eq!(functions.game.take_printed(), ["console: runscript boom: Success"]);
        let notes = functions.game.world.take_notes();
        assert!(
            notes.iter().any(|line| line.starts_with("runscript boom:")),
            "expected logged error note, got {notes:?}"
        );
    }

    /// `Console::Command_RunScript` (0x006D8130) hands `RunScript` the name as the line gave it (the CALL at
    /// 0x006D8409), and `CVirtualMachine::LoadScript` (0x00A2DC10) keeps that string as the running script's name: the
    /// script found without case answers GetCurrentScriptName and GetCurrentScriptResource in the line's casing, not
    /// in the casing the script is held under.
    #[test]
    fn command_run_script_0x006d8130_runs_the_script_under_the_name_as_the_line_gave_it() {
        use crate::scripting::commands::names::{
            GET_CURRENT_SCRIPT_NAME, GET_CURRENT_SCRIPT_RESOURCE, RESOURCE_TO_STRING,
        };

        /// The one script there is, found in any ASCII case as the install's resources are.
        struct AnyCase(Arc<Script>);

        impl crate::scripting::events::Scripts for AnyCase {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                name.eq_ignore_ascii_case(&self.0.name).then(|| Arc::clone(&self.0))
            }
        }

        let action = |command, args| Op::Action { command, args };
        let mut scripts = AnyCase(Arc::new(Script::assemble(
            "probe",
            vec![
                Op::Const(Value::Int(0)),
                action(GET_CURRENT_SCRIPT_NAME, 0),
                action(PRINT_STRING, 2),
                Op::Const(Value::Int(0)),
                action(GET_CURRENT_SCRIPT_RESOURCE, 0),
                action(RESOURCE_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ],
        )));
        let caller = Arc::new(Script::assemble(
            "caller",
            vec![text("runscript PrObE"), action(DEBUG_CONSOLE_COMMAND, 1), Op::Retn],
        ));
        let mut world = World::default();
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let mut machine = Machine::default();
        machine.run(&caller, &mut functions).unwrap();
        assert_eq!(machine.stack(), [Value::String(Arc::from("Success"))]);
        let mut log = functions.game.take_printed();
        // The console's own line of the answer is the last.
        log.pop();
        assert_eq!(log, ["PrObE", "PrObE.ncs"]);
    }
}
