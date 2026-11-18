//! The printing and logging script commands' handlers (PrintInteger to PrintToLogWindow, Probe), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::{Functions, float_to_string};
use crate::scripting::machine::Machine;

impl Functions<'_> {
    // PrintToLogWindow (handler 0x0064E370): pops the text (0x0064E3BA), and the prefix only with a second argument; it shows
    // nothing (the log line here is Paragon's trace). A failed pop is the script's -639.
    // `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230) is the same body on the client's machine: the text popped
    // (0x006D4280), the prefix with 2 arguments or more (`CMP nArgs,2 / JL`, 0x006D4292-0x006D42A2; the pop at
    // 0x006D42AF), a failed pop -639 (0x006D42DC), else 0 (0x006D434C).
    // Left of it: the `GUI::PrintToLogWindowMessage` (text, prefix, true; 0x006D42F3) it sends to the GUI system
    // (0x006D430E). No handler is filed for that class (its class info 0x00BF6EB0 is named by its own GetType and
    // InitType alone), and the one for its parent `GUIMessage` is `GameModeController`'s (0x006405D0), not the
    // receiver's; the GUI system's catch-all for `Message` (0x00523920, filed by 0x00523CF0) passes it to its
    // `ScaleformManager` (+0x120, set at 0x00523E3B), whose handlers are the movie and cursor messages' alone: the
    // lookup (`MessageRegistry::Find` 0x004D82A0) finds none there. Nothing is drawn or stored.
    // Left too: its slot in the client's own table, 41 (0x006DB633, `CClientVirtualMachineCommands::InitializeCommands`
    // 0x006DB420). Paragon runs every script on the one machine, by script.ldf's numbers, where this is 82.
    pub(in crate::scripting::commands) fn print_to_log_window(
        &mut self,
        m: &mut Machine,
        args: u8,
    ) -> Result<(), String> {
        let s = m.pop_string()?; // 0x0064E3BA
        // 0x0064E370: `CMP argcount,2 / JL` at 0x0064E3D6 skips the second StackPopString (0x0064E3E3).
        if args >= 2 {
            m.pop_string()?;
        }
        self.game.print(s.to_string());
        Ok(())
    }

    // SendGameEventRunDatabase (handler 0x0064E4E0): pops, each with its type checked (a failed pop is -639), an int, two
    // objects, two ints and two strings, and a third string only with 8 arguments or more; else the exe fills a default
    // string. It sends nothing, the game's telemetry.
    pub(in crate::scripting::commands) fn send_game_event_run_database(
        &mut self,
        m: &mut Machine,
        args: u8,
    ) -> Result<(), String> {
        m.pop_int()?; // 0x0064E5BC
        m.pop_object()?; // 0x0064E5D4
        m.pop_object()?; // 0x0064E5EC
        m.pop_int()?; // 0x0064E600
        m.pop_int()?; // 0x0064E614
        m.pop_string()?; // 0x0064E628
        m.pop_string()?; // 0x0064E63C
        // 0x0064E4E0: `CMP argcount,8 / JL` at 0x0064E64D skips the eighth pop (0x0064E65E); a failed pop leaves by the error exit at 0x0064E6E9 (the pop's `?` here).
        if args >= 8 {
            m.pop_string()?;
        }
        Ok(())
    }

    // PrintInteger 0x0064DF50: pops the value, then bPrepend; the exe writes nothing (the log line here is Paragon's trace).
    pub(in crate::scripting::commands) fn print_integer(&mut self, m: &mut Machine) -> Result<(), String> {
        let n = m.pop_int()?;
        m.pop_int()?;
        self.game.print(n.to_string());
        Ok(())
    }

    // PrintFloat 0x0064DFA0: four pops, the float never written by the exe (the log line here is Paragon's trace).
    pub(in crate::scripting::commands) fn print_float(&mut self, m: &mut Machine) -> Result<(), String> {
        let f = m.pop_float()?;
        let width = m.pop_int()?;
        let decimals = m.pop_int()?;
        m.pop_int()?;
        self.game.print(float_to_string(f, width, decimals));
        Ok(())
    }

    // PrintString 0x0064E0F0: two pops, nothing written by the exe (the log line here is Paragon's trace).
    pub(in crate::scripting::commands) fn print_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.pop_int()?;
        self.game.print(s.to_string());
        Ok(())
    }

    // `ScriptCommand::PRINTTOLOG` 0x00668820: the string peeked (`StackPeekString` 0x00A2D1E0, called at 0x0066882E; a
    // cell that is no string fails the command, -639 at 0x00668837, the stack untouched, as `pop_string`'s `Err`
    // leaves it), written on the Script channel ([`SCRIPT_LOG_CHANNEL`], `PUSH 0x14` at 0x00668869; `ECLog::LogNoFlush`
    // at 0x0066887B), then its cell popped (`StackPopCells(1)` at 0x0066888B). The line is Paragon's trace's own form,
    // as LogTrace's: the exe's file line (format 0x00B03AB0, source 0x00B082F8 and line 0x1025) is `ECLog`'s to shape.
    pub(in crate::scripting::commands) fn print_to_log(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        self.game
            .print(format!("[{}] {s}", crate::world::game::SCRIPT_LOG_CHANNEL));
        Ok(())
    }

    // PrintToLogAndFlush 0x0064E250 (pops, writes nothing; the log line here is Paragon's trace).
    pub(in crate::scripting::commands) fn print_to_log_and_flush(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        self.game.print(s.to_string());
        Ok(())
    }

    // PrintObject 0x0064E1A0: pops the object and bPrepend, never looks it up.
    pub(in crate::scripting::commands) fn print_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // The object's id, as ObjectToString writes it.
        let o = m.pop_object()?;
        m.pop_int()?;
        self.game.print(format!("{o:x}"));
        Ok(())
    }

    // PrintVector 0x0064E1F0: pops the vector and bPrepend, nothing else.
    pub(in crate::scripting::commands) fn print_vector(&mut self, m: &mut Machine) -> Result<(), String> {
        // As VectorToString writes it.
        let v = m.pop_vector()?;
        m.pop_int()?;
        self.game.print(format!("{:.3} {:.3} {:.3}", v.x, v.y, v.z));
        Ok(())
    }

    // Probe 0x0064E8B0: pops the string, then the float (0x0064E8F0), and uses neither: no log line, no state.
    pub(in crate::scripting::commands) fn probe(&mut self, m: &mut Machine) -> Result<(), String> {
        m.pop_string()?;
        m.pop_float()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::machine::tests_support::tests::{Table, execute_then_print, handle_then_print, s};
    use crate::scripting::commands::names::{DEPRECATED_EXECUTE_SCRIPT, GET_TAG, PRINT_OBJECT, PRINT_STRING};
    use crate::scripting::machine::{Host, Machine};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// PrintString (0x0064E0F0) given one cell where it pops two: no count is checked before the handler
    /// (`ExecuteCommand` 0x0064DD60), its second pop (`StackPopInteger` 0x00A2F3C0) finds no cell and the script fails.
    #[test]
    fn a_handler_short_of_cells_fails_at_its_own_pop() {
        let mut world = World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s("hello"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let error = Machine::default()
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap_err();
        assert!(error.what.contains("the stack is empty"), "{error}");
    }

    #[test]
    fn a_script_executed_on_an_object() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // bark: print OBJECT_SELF's tag and object.
        let bark = Script::assemble(
            "bark",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_TAG,
                    args: 1,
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
        );
        let mut scripts = Table([("bark".to_owned(), Arc::new(bark))].into_iter().collect());
        // Deprecated_ExecuteScript(R"bark", dog); then go on.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(dog)),
                s("bark"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        Machine::default().run(&script, &mut functions).unwrap();
        let expected = ["dog".to_owned(), format!("{dog:x}"), "after".to_owned()];
        assert_eq!(functions.game.printed(), expected);
        // With no scripts to run it from, an error.
        let error = Machine::default()
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap_err();
        assert!(error.what.contains("no scripts"), "{error}");
    }

    /// The module's id (Attribute::Get at +4, 0x005FE85E) is the owner RunScript runs the script for: OBJECT_SELF.
    #[test]
    fn module_run_event_script_runs_for_the_module() {
        let mut world = World::default();
        let module = world.module();
        let me = Script::assemble(
            "m_self",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("m_self".to_owned(), Arc::new(me))].into_iter().collect());
        let log = handle_then_print(&mut world, &mut scripts, module, "m_self");
        assert_eq!(log, [format!("{module:x}"), "after".to_owned()]);
    }

    /// The handler drops RunScript's answer (0x00653EA8, then `XOR EAX,EAX` at 0x00653ECC): a nested script that aborts
    /// ends alone, what it did before stays done, and the caller goes on.
    #[test]
    fn execute_script_0x00653de0_an_aborted_script_does_not_end_the_caller() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // broken: prints "inner", then PrintString on an empty stack, a failed pop (-639) that aborts it.
        let broken = Script::assemble(
            "broken",
            vec![
                Op::Const(Value::Int(0)),
                s("inner"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("not reached"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("broken".to_owned(), Arc::new(broken))].into_iter().collect());
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("broken")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(functions.game.printed().first().map(String::as_str), Some("inner"));
        assert_eq!(functions.game.printed().last().map(String::as_str), Some("after"));
        assert!(
            !functions.game.printed().iter().any(|l| l == "not reached"),
            "{:?}",
            functions.game.take_printed()
        );
    }

    /// A nested script that aborts with cells of its own on the stack has them cut by RunLoadedScript (0x00A31D00, the
    /// Truncate at 0x00A31DFE), RunScript answers 0 (`JNZ` at 0x00A3200D) and the handler answers 0 all the same
    /// (0x00653ECC): the caller's cell under the arguments is still there when it ends.
    #[test]
    fn execute_script_0x00653de0_an_aborted_script_leaves_the_callers_stack() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // Two cells, then PrintString with an int on top: a failed pop.
        let broken = Script::assemble(
            "broken",
            vec![
                Op::Const(Value::Int(99)),
                Op::Const(Value::Int(98)),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("broken".to_owned(), Arc::new(broken))].into_iter().collect());
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(Value::Object(dog)),
                s("broken"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(machine.stack(), [Value::Int(7)]);
    }

    /// ExecuteCommand hands the handler the call's argument count (0x0064DD79-0x0064DD7D): PrintToLogWindow (0x0064E370)
    /// pops its prefix only for 2 arguments or more, so with 1 the cell under the text stays.
    #[test]
    fn execute_command_0x0064dd60_passes_the_argument_count() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("prefix")));
        machine.push(Value::String(Arc::from("text")));
        Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            crate::scripting::commands::names::PRINT_TO_LOG_WINDOW,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [Value::String(Arc::from("prefix"))]);
        machine.push(Value::String(Arc::from("text")));
        Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            crate::scripting::commands::names::PRINT_TO_LOG_WINDOW,
            2,
        )
        .unwrap();
        assert!(machine.stack().is_empty());
    }

    /// PrintToLog run on `stack` (the last cell on top) with one argument: its answer, the stack it leaves and its log.
    fn print_to_log(stack: &[Value]) -> (Result<(), String>, Vec<Value>, Vec<String>) {
        let mut world = World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let mut f = crate::scripting::delivery::functions(&mut world);
        let answer = Host::call(&mut f, &mut machine, crate::scripting::commands::names::PRINT_TO_LOG, 1);
        (answer, machine.stack().to_vec(), f.game.take_printed())
    }

    /// `ScriptCommand::PRINTTOLOG` (0x00668820): with a string on top, that one cell is popped (`StackPopCells(1)` at
    /// 0x0066888B) and nothing is pushed (0x00668890); the cell beneath stays.
    #[test]
    fn print_to_log_0x00668820_pops_one_cell_and_pushes_nothing() {
        let (answer, stack, _) = print_to_log(&[I(7), Value::String(Arc::from("hello"))]);
        assert!(answer.is_ok());
        assert_eq!(stack, [I(7)]);
    }

    /// 0x00668869, 0x0066887B: the string is written once, as given, on the Script channel ([`SCRIPT_LOG_CHANNEL`]).
    #[test]
    fn print_to_log_0x00668820_writes_the_string_on_the_script_channel() {
        use crate::world::game::SCRIPT_LOG_CHANNEL;
        let (_, _, log) = print_to_log(&[Value::String(Arc::from("hello"))]);
        assert_eq!(log, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }

    /// 0x0066882E-0x00668837: a top cell that is no string fails the command (-639) before anything is written, the stack
    /// as it was.
    #[test]
    fn print_to_log_0x00668820_fails_without_a_string_and_writes_nothing() {
        let (answer, stack, log) = print_to_log(&[I(7), I(3)]);
        assert!(answer.is_err());
        assert_eq!(stack, [I(7), I(3)]);
        assert!(log.is_empty(), "{log:?}");
        // 0x00A2D1F3: no cell at depth 0 is the same failure.
        let (answer, stack, log) = print_to_log(&[]);
        assert!(answer.is_err());
        assert!(stack.is_empty());
        assert!(log.is_empty(), "{log:?}");
    }

    /// PrintToLog writes on the Script channel; PrintToLogAndFlush (0x0064E250) is another command, whose line is not
    /// PrintToLog's.
    #[test]
    fn print_to_log_0x00668820_is_not_print_to_log_and_flush() {
        use crate::world::game::SCRIPT_LOG_CHANNEL;
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("hello")));
        let mut f = crate::scripting::delivery::functions(&mut world);
        Host::call(
            &mut f,
            &mut machine,
            crate::scripting::commands::names::PRINT_TO_LOG_AND_FLUSH,
            1,
        )
        .unwrap();
        assert!(machine.stack().is_empty());
        assert_ne!(f.game.printed(), [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::scripting::commands::machine::tests_support::script_command_tests::{run_action, text};
    use crate::scripting::commands::names::{PRINT_TO_LOG_WINDOW, PROBE, SEND_GAME_EVENT_RUN_DATABASE};
    use crate::scripting::value::Value;

    /// `ScriptCommand::PRINTTOLOGWINDOW` (0x0064E370): the second string is popped only with 2 arguments or more (`CMP argcount,2 /
    /// JL`, 0x0064E3D6), so a call of one leaves the cell below alone.
    #[test]
    fn printtologwindow_0x0064e370_pops_the_second_string_only_with_two_arguments() {
        let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7), text("hello")], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Int(7)], "one cell popped");
        let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![text("prefix"), text("hello")], 2);
        result.unwrap();
        assert!(stack.is_empty());
        let (result, _, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(1), text("hello")], 2);
        assert!(result.is_err(), "a wrong-typed second pop fails (-639)");
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with one argument the text alone is popped (StackPopString at
    /// 0x006D4280), the `JL` at 0x006D42A2 skips the second pop, and the command succeeds (0 at 0x006D434C), the cell below
    /// left on the stack.
    #[test]
    fn printtologwindow_0x006d4230_one_argument_pops_the_text_alone() {
        let (result, stack, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7), text("hello")], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(log, ["hello"]);
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with two arguments (`CMP nArgs,2 / JL`, 0x006D4292-0x006D42A2)
    /// the prefix is popped after the text (0x006D42AF), both consumed, and the command succeeds.
    #[test]
    fn printtologwindow_0x006d4230_two_arguments_pop_text_then_prefix() {
        let (result, stack, log) = run_action(
            PRINT_TO_LOG_WINDOW,
            vec![Value::Int(3), text("prefix"), text("hello")],
            2,
        );
        result.unwrap();
        assert_eq!(stack, [Value::Int(3)], "two cells popped, the third left");
        assert_eq!(log, ["hello"], "the text is the top cell, the prefix the one under it");
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): a first pop that fails (`JZ` at 0x006D4287) is the script's -639
    /// (0x006D42DC); nothing is printed.
    #[test]
    fn printtologwindow_0x006d4230_a_failed_text_pop_fails_the_command() {
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![text("prefix"), Value::Int(7)], 2);
        assert!(result.is_err());
        assert!(log.is_empty());
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7)], 1);
        assert!(result.is_err());
        assert!(log.is_empty());
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with two arguments a second pop that fails (the `JNZ` at
    /// 0x006D42B6 not taken) is the script's -639 (0x006D42C8 to 0x006D42DC); nothing is printed.
    #[test]
    fn printtologwindow_0x006d4230_a_failed_prefix_pop_fails_the_command() {
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(1), text("hello")], 2);
        assert!(result.is_err());
        assert!(log.is_empty());
    }

    /// `ScriptCommand::SENDGAMEEVENTTORUNDB` (0x0064E4E0): an int, two objects, two ints and two strings, and a third string only
    /// with 8 arguments (`CMP argcount,8 / JL`, 0x0064E64D); each pop's type is checked (0x0064E6E9: a failure is -639).
    #[test]
    fn sendgameeventtorundb_0x0064e4e0_pops_seven_or_eight_cells_by_type() {
        // The top of the stack is the last cell: the first pop is the int.
        let seven = vec![
            text("b"),
            text("a"),
            Value::Int(1),
            Value::Int(2),
            Value::Object(3),
            Value::Object(4),
            Value::Int(5),
        ];
        let mut below = vec![Value::Int(99)];
        below.extend(seven.clone());
        let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, below, 7);
        result.unwrap();
        assert_eq!(stack, [Value::Int(99)], "seven popped, the cell below kept");
        let mut eight = vec![Value::Int(99), text("c")];
        eight.extend(seven.clone());
        let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, eight, 8);
        result.unwrap();
        assert_eq!(stack, [Value::Int(99)]);
        let mut wrong = seven;
        wrong[6] = text("not an int");
        let (result, _, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, wrong, 7);
        assert!(result.is_err());
    }

    /// `ScriptCommand::PROBE` (0x0064E8B0): pops a string and a float and writes nothing, the log included.
    #[test]
    fn probe_0x0064e8b0_pops_and_logs_nothing() {
        let (result, stack, log) = run_action(PROBE, vec![Value::Float(1.5), text("x")], 2);
        result.unwrap();
        assert!(stack.is_empty());
        assert!(log.is_empty(), "no log line (0x0064E8F0)");
    }
}
