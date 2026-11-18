//! The console's commands (`DEBUG_ConsoleCommand`).

use crate::gui::RUNSCRIPT_VAR;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    /// The console's Execute (slot 4, 0x008425C0, the console 0x008445D0; DAOLib dev/script_commands/actionsys.md,
    /// DEBUG_ConsoleCommand, read 2026-10-29 by lib-agent-2) with the flag 0 (0x0064E990): `console_execute`.
    pub(crate) fn console_command(&mut self, line: &str) -> Result<String, String> {
        self.console_execute(line, false)
    }

    /// `ExpandNestedCommands` (0x00841660, called at 0x0084261F): the line with each `[command]` replaced by its answer. A line
    /// starting `trace` (0x00840FB0 against 0x00B2B110, case-sensitive) is not expanded. Else each `[` (0x008417C1) with a `]` after it (0x008417F8) gives the text before it, a space (0x00AF0CA4), and, when
    /// the command inside, itself expanded (0x008418DC), is not empty, its answer (the console's Execute with the flag 1,
    /// 0x0084191B) and a space; the text after the last `]` follows. One trailing carriage return or newline is cut
    /// (0x00841727, 0x0084174D, 0x00841A62, 0x00841A89; the cut itself 0x00841A98). A `[` with no `]` after it ends the scan (0x008417FF). Not done: the exe's scan
    /// for `]` is never moved back to the next `[` after a pair (0x008419B6 keeps EBX), so a line with a `]` before a `[`
    /// or with a second pair makes it loop for ever; here the scan goes on past each pair.
    fn expand_nested_commands(&mut self, text: &str) -> Result<String, String> {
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
                let inner = self.expand_nested_commands(&text[open + 1..close])?;
                if !inner.is_empty() {
                    result.push_str(&self.console_execute(&inner, true)?);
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

    /// The console's Execute (slot 4, 0x008425C0; the flag is the second argument, set for a nested command): an empty line
    /// answers ""; otherwise the line is expanded (`expand_nested_commands`), the command word runs from the first
    /// character that is not a space, tab or newline (0x00AF029C; 0x0084264A) to the next one (0x0084265E), and the
    /// text after the whitespace that follows the word (0x008426AF), to the line's end, is its argument, "" when
    /// nothing but whitespace follows. A line of only whitespace makes the exe's `substr` throw (0x00842678): `Err`
    /// here. The word is lower-cased and looked up among the registered ones, which the shipped exe has three of
    /// (`RegisterConsoleCommand` 0x00844920's call sites): `refreshmoduleresources`, `addrecipe` and `runscript`.
    /// Any other answers `ERROR: Cannot execute function "<the line as given>"` (0x00B2B128 and 0x00B2B16C, joined at
    /// 0x008427D4), or "" with the flag set (0x00842762). With the flag 0 the console prints the answer (its slot 12,
    /// 0x008428B5): there is no console here, so it is logged.
    fn console_execute(&mut self, line: &str, quiet: bool) -> Result<String, String> {
        const SPACE: [char; 3] = [' ', '\t', '\n'];
        if line.is_empty() {
            return Ok(String::new());
        }
        let expanded = self.expand_nested_commands(line)?;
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
            // 0x00616C70: the answer is first the usage; with a non-empty argument (0x004C0E80) and the party's inventory
            // (party +0x20C) the argument's int (ForScript_StringToInt) is learnt (`Inventory::LearnRecipe` 0x007408B0:
            // appended unless known) and the answer is "Added recipe %d".
            "addrecipe" => {
                if rest.is_empty() || self.world.get(self.world.party()).is_none() {
                    "AddRecipe [recipe ID]".to_owned()
                } else {
                    let id = crate::scripting::commands::leading_int(rest);
                    let party = self.world.party();
                    crate::game::crafting::learn_recipe(self.world, party, id);
                    format!("Added recipe {id}")
                }
            }
            // 0x006D8130 (read here, GOG): the script is the argument up to its first whitespace; "<it>.ncs" not found
            // (Resources::Find 0x004C5E40 at 0x006D8277) answers "Failure: No such script" (0x00B11444); else it is run
            // at once (`CVirtualMachine::RunScript` 0x00A31E70 at 0x006D8409) on the controlled creature
            // (`[[app+0xD0]+0x5C]`, valid when not -1), with no event, and the answer is "Success" (0x00ADE42C) whatever
            // the run did. With no module (0x005D4FC0) it answers "FAILURE" (0x00B03B0C), which a running script never
            // meets. Before the run, the text after the script's name is written to the module's local string
            // `RUNSCRIPT_VAR` (`ForScript_SetLocalString` 0x00703E30 at 0x006D83ED, on the module's table +0x394):
            // the argument from the first character that is not whitespace (0x004C10C0 at 0x006D8356) after the
            // name's end, to the argument's end (0x006D8371), "" (0x00ADEF14 at 0x006D839A) where there is none; with
            // no whitespace in the argument the search starts at 0 (0x006D833F), so the text is the whole argument,
            // the name itself. The write's create flag is 0 (0x006D83D1; `FindOrCreateVariable` 0x00703BF0 adds a
            // record only with it set), so only a module that already has the variable takes it, marked changed
            // (the flag 1 at 0x006D83CF, the record's +0x10).
            "runscript" => {
                let name_end = rest.find(SPACE);
                let name = &rest[..name_end.unwrap_or(rest.len())];
                let from = name_end.unwrap_or(0);
                let text = rest[from..]
                    .find(|c| !SPACE.contains(&c))
                    .map_or("", |k| &rest[from + k..]);
                let caller = crate::game::party::selection::controlled(self.world);
                let found = self
                    .scripts
                    .as_deref_mut()
                    .and_then(|scripts| scripts.load(name).map(|script| (script, scripts)));
                match found {
                    None => "Failure: No such script".to_owned(),
                    Some((script, scripts)) => {
                        let module = self.world.module();
                        if let Some(module) = self
                            .world
                            .get_mut(module)
                            .filter(|module| module.locals.strings.contains_key(RUNSCRIPT_VAR))
                        {
                            module.locals.strings.insert(RUNSCRIPT_VAR.to_owned(), text.to_owned());
                        }
                        let mut inner = Functions {
                            world: &mut *self.world,
                            log: Vec::new(),
                            event: None,
                            scripts: Some(scripts),
                            data: self.data,
                        };
                        let mut machine = Machine::default();
                        machine.caller = caller;
                        let result = machine.run(&script, &mut inner);
                        self.log.append(&mut inner.log);
                        result.map_err(|e| format!("in {e}"))?;
                        "Success".to_owned()
                    }
                }
            }
            _ if quiet => String::new(),
            _ => format!("ERROR: Cannot execute function \"{line}\""),
        };
        if !quiet {
            self.log.push(format!("console: {line}: {answer}"));
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::RUNSCRIPT_VAR;
    use crate::scripting::commands::Functions;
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

    /// The one script there is, `echo`: it prints the module's local string RUNSCRIPT_VAR as it reads it, then the object
    /// it runs on.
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
            .get_mut(module)
            .unwrap()
            .locals
            .strings
            .declare(RUNSCRIPT_VAR.to_owned(), "old".to_owned());
        world
    }

    /// The line given to DEBUG_ConsoleCommand by a script: the answer, and what `echo` printed (none where it did not run).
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
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut echo);
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        let Some(Value::String(answer)) = machine.stack().first() else {
            panic!("no answer: {:?}", machine.stack());
        };
        let mut log = functions.log;
        // The console's own line of the answer is the last.
        log.pop();
        (answer.to_string(), log)
    }

    fn variable(world: &World) -> Option<String> {
        world
            .get(world.module())
            .unwrap()
            .locals
            .strings
            .get(RUNSCRIPT_VAR)
            .cloned()
    }

    /// 0x006D8130: the script's name is the argument up to its first space, tab or newline (0x004C1090 with 0x00AF029C at
    /// 0x006D8204, the substr at 0x006D821C), the whole argument with none (0x006D8246).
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

    /// 0x006D8130: "<name>.ncs" not found (0x006D8277) answers "Failure: No such script" (0x00B11444 at 0x006D82BB) before
    /// the write and the run: nothing runs and the module's variable keeps its value, unchanged.
    #[test]
    fn command_run_script_0x006d8130_answers_no_such_script_and_writes_nothing() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, "runscript howl at the moon");
        assert_eq!(answer, "Failure: No such script");
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(variable(&world).as_deref(), Some("old"));
        let module = world.get(world.module()).unwrap();
        assert!(!module.locals.is_changed(LocalKind::Text, RUNSCRIPT_VAR));
    }

    /// 0x006D8130: the script found is run at once (0x006D8409) on the controlled creature ([[app+0xD0]+0x5C], 0x006D83B4)
    /// and the answer is "Success" (0x00ADE42C at 0x006D8458).
    #[test]
    fn command_run_script_0x006d8130_runs_the_script_on_the_controlled_creature_and_answers_success() {
        let mut world = World::default();
        let controlled = crate::game::party::selection::controlled(&world);
        assert_ne!(controlled, OBJECT_INVALID);
        let (answer, log) = console(&mut world, "runscript echo");
        assert_eq!(answer, "Success");
        assert_eq!(log.last(), Some(&format!("{controlled:x}")));
    }

    /// 0x006D8130: before the run (0x006D83ED, then 0x006D8409) the module's RUNSCRIPT_VAR (key {0, 0xF}) is set to the
    /// argument from the first character that is not whitespace after the name (0x004C10C0 at 0x006D8356) to the
    /// argument's end (0x006D8371): the script reads the new text.
    #[test]
    fn command_run_script_0x006d8130_sets_runscript_var_to_the_text_after_the_name_before_the_run() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, "runscript echo \t\n 12  gold\tcoins ");
        assert_eq!(answer, "Success");
        assert_eq!(log[0], "12  gold\tcoins ");
        assert_eq!(variable(&world).as_deref(), Some("12  gold\tcoins "));
    }

    /// 0x006D8130: with only whitespace after the name the text is "" (0x00ADEF14 at 0x006D839A, from 0x006D835E).
    #[test]
    fn command_run_script_0x006d8130_sets_runscript_var_empty_when_only_whitespace_follows_the_name() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, "runscript echo \t ");
        assert_eq!(answer, "Success");
        assert_eq!(log[0], "");
        assert_eq!(variable(&world).as_deref(), Some(""));
    }

    /// 0x006D8130: with no whitespace in the argument the search for the text starts at 0 (`XOR ESI,ESI` at 0x006D833F),
    /// so the text is the whole argument, the script's name.
    #[test]
    fn command_run_script_0x006d8130_sets_runscript_var_to_the_name_when_the_argument_has_no_whitespace() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, "runscript echo");
        assert_eq!(answer, "Success");
        assert_eq!(log[0], "echo");
        assert_eq!(variable(&world).as_deref(), Some("echo"));
    }

    /// 0x006D8130 with `FindOrCreateVariable` 0x00703BF0: the write's create flag is 0 (0x006D83D1), so a module without
    /// the variable stays without it, the script running all the same; one that has it takes the text marked changed
    /// (the flag 1 at 0x006D83CF, the record's +0x10 at 0x00703E5C).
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
                .get(module)
                .unwrap()
                .locals
                .is_changed(LocalKind::Text, RUNSCRIPT_VAR)
        );
        assert_eq!(console(&mut world, "runscript echo 12").0, "Success");
        assert_eq!(variable(&world).as_deref(), Some("12"));
        assert!(
            world
                .get(module)
                .unwrap()
                .locals
                .is_changed(LocalKind::Text, RUNSCRIPT_VAR)
        );
    }

    /// Console::ExecuteCommand 0x008425C0: a line that is not empty (0x00842602) but is only spaces, tabs and newlines once
    /// expanded has no word: the search at 0x0084264A finds none and the substr at 0x00842678 throws, so nothing runs
    /// and no answer is given.
    #[test]
    fn console_execute_0x008425c0_fails_on_a_line_of_only_whitespace() {
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        for line in [" ", " \t\n ", "\n"] {
            assert!(f.console_command(line).is_err(), "{line:?}");
        }
        assert!(f.log.is_empty(), "{:?}", f.log);
        assert!(f.world.party_recipes().is_empty());
    }

    /// Console::ExecuteCommand 0x008425C0: the argument is the line from the first character after the word that is not
    /// whitespace (0x008426AF) to its end (the substr at 0x008426D0): the whitespace inside it and after it is kept.
    /// Here the argument "echo  a\tb " reaches runscript (0x006D8130), whose text after the name is "a\tb ".
    #[test]
    fn console_execute_0x008425c0_keeps_the_arguments_whitespace_after_its_start() {
        let mut world = world_with_the_variable();
        let (answer, log) = console(&mut world, " \t runscript \t echo  a\tb ");
        assert_eq!(answer, "Success");
        assert_eq!(log[0], "a\tb ");
        assert_eq!(variable(&world).as_deref(), Some("a\tb "));
    }

    /// Console::ExecuteCommand 0x008425C0 under ExpandNestedCommands (0x00841660, the flag 1 at 0x0084191B): an unknown
    /// nested command answers "" (0x00842755, the jump at 0x00842762), not the error, so nothing of it reaches the
    /// outer command's argument. "addrecipe [nosuch]5" expands to "addrecipe   5" and learns 5.
    #[test]
    fn console_execute_0x008425c0_answers_an_unknown_nested_command_with_nothing() {
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        assert_eq!(f.console_command("addrecipe [nosuch]5").unwrap(), "Added recipe 5");
        assert_eq!(f.world.party_recipes(), [5]);
    }

    /// Console::ExecuteCommand 0x008425C0: with the flag clear the answer is printed (PrintAt, slot +0x30, at 0x0084287C for
    /// an unknown word and 0x008428D2 for a registered one; logged here, under the line as given); a nested command,
    /// run with the flag set, prints nothing (0x008428B5, 0x00842762).
    #[test]
    fn console_execute_0x008425c0_prints_only_the_unflagged_answer() {
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        let line = "refreshmoduleresources [refreshmoduleresources] [nosuch]";
        assert_eq!(f.console_command(line).unwrap(), "Module Resources Refreshed");
        assert_eq!(f.log, [format!("console: {line}: Module Resources Refreshed")]);
        f.log.clear();
        assert_eq!(
            f.console_command("nosuch").unwrap(),
            "ERROR: Cannot execute function \"nosuch\""
        );
        assert_eq!(f.log, ["console: nosuch: ERROR: Cannot execute function \"nosuch\""]);
    }
}

/// Contracts of the console (`DEBUG_ConsoleCommand`, script command 704), through the script machine's public entry point.
#[cfg(test)]
mod console_tests {
    use crate::scripting::commands::names::DEBUG_CONSOLE_COMMAND;
    use crate::scripting::value::Value;
    use std::sync::Arc;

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

    /// The command's script run with `cells` pushed under it (the first on top): whether the run failed, and the stack left.
    fn run_with(world: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::Functions;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: DEBUG_CONSOLE_COMMAND,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let failed = machine.run(&script, &mut Functions::new(world)).is_err();
        (failed, machine.stack().to_vec())
    }

    /// DEBUG_ConsoleCommand 0x0064E990: the line is popped by StackPopString (0x0064E9E7); a cell that is no string, or none,
    /// fails the command with -639 (0x0064E9EE..0x0064EA13) before the console is called: nothing runs, no answer is pushed.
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

    /// DEBUG_ConsoleCommand 0x0064E990: the line goes to the console's Execute (slot +0x10 of 0x008445D0, 0x0064EA27), so the
    /// command it names takes effect: "addrecipe 12" learns recipe 12, once per call.
    #[test]
    fn console_command_0x0064e990_runs_the_line_through_the_console() {
        assert_eq!(run("addrecipe 12").1, vec![12]);
        assert_eq!(run("AddRecipe 7").1, vec![7]);
        assert_eq!(run("nosuch 12").1, Vec::<u32>::new());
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
}
