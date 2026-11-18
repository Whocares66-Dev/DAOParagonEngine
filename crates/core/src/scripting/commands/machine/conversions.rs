//! The conversion script commands' handlers (IntToFloat to FloatToString, GetStringLength), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::{Functions, float_to_string, leading_int, text};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    // IntToFloat 0x0064F3A0, FloatToInt 0x0064F3F0 (truncates; NaN and out of range give i32::MIN, the x87's
    // integer indefinite, where Rust would saturate), IntToString 0x0064F440, StringToInt 0x0064F510,
    // FloatToString 0x00669100 (the width is the whole field's, padded with spaces).
    pub(in crate::scripting::commands) fn int_to_float(&mut self, m: &mut Machine) -> Result<(), String> {
        let i = m.pop_int()?;
        m.push(Value::Float(i as f32));
        Ok(())
    }

    pub(in crate::scripting::commands) fn float_to_int(&mut self, m: &mut Machine) -> Result<(), String> {
        let f = m.pop_float()?;
        m.push(Value::Int(if f.is_nan() || f.abs() >= 2_147_483_648.0 {
            i32::MIN
        } else {
            f as i32
        }));
        Ok(())
    }

    pub(in crate::scripting::commands) fn int_to_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let i = m.pop_int()?;
        m.push(text(i.to_string()));
        Ok(())
    }

    pub(in crate::scripting::commands) fn string_to_int(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.push(Value::Int(leading_int(&s)));
        Ok(())
    }

    pub(in crate::scripting::commands) fn float_to_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let f = m.pop_float()?;
        let width = m.pop_int()?;
        let decimals = m.pop_int()?;
        m.push(text(float_to_string(f, width, decimals))); // 0x00669100
        Ok(())
    }

    pub(in crate::scripting::commands) fn get_string_length(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.push(Value::Int(s.encode_utf16().count() as i32)); // in UTF-16 units (0x00657CC0)
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::machine::tests_support::tests::{Table, run_ops, st};
    use crate::scripting::commands::names::GET_STRING_LENGTH;
    use crate::scripting::commands::names::{
        ADD_COMMAND, COMMAND_PLAY_ANIMATION, COMMAND_WAIT, GET_COMMAND_QUEUE_SIZE, GET_CURRENT_EVENT,
        GET_EVENT_INTEGER, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::commands::{
        CRT_SIGNIFICANT_DIGITS, FLOAT_TO_STRING_MAX_DECIMALS, FLOAT_TO_STRING_MAX_WIDTH, X87_INDEFINITE,
    };
    use crate::scripting::events::dispatch;
    use crate::scripting::events::{EventData, Queued};
    use crate::scripting::machine::{Host, Machine};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    #[test]
    fn commands_queued_carried_out_and_completed() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 0.0));
        world.get_mut(creature).unwrap().script = "creature_core".into();
        // AddCommand(OBJECT_SELF, CommandPlayAnimation(640, 1, 0, 1)); then
        // AddCommand(OBJECT_SELF, CommandWait(2.5)); then print the queue's size.
        let creature_core = Script::assemble(
            "creature_core",
            vec![
                Op::Const(Value::Int(-1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(640)),
                Op::Action {
                    command: COMMAND_PLAY_ANIMATION,
                    args: 4,
                },
                Op::SelfObject,
                Op::Action {
                    command: ADD_COMMAND,
                    args: 5,
                },
                Op::MovSp(-4),
                Op::Const(Value::Int(-1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(2.5)),
                Op::Action {
                    command: COMMAND_WAIT,
                    args: 1,
                },
                Op::SelfObject,
                Op::Action {
                    command: ADD_COMMAND,
                    args: 5,
                },
                Op::MovSp(-4),
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_COMMAND_QUEUE_SIZE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                // The event's integer 0 and 1, as COMMAND_COMPLETE carries them.
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let scripts = Table(
            [("creature_core".to_owned(), Arc::new(creature_core))]
                .into_iter()
                .collect(),
        );
        let installed = crate::test_support::install_scripts(&mut world, scripts, None);
        let mut scripts = installed.scripts();
        let mut spawn = EventData::new(3);
        spawn.target = creature;
        world.queue(Queued {
            at: 0.0,
            event: spawn,
            script: None,
        });
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["2", "0"]);
        // The host takes the first command: the animation, with its arguments as given.
        let first = world.start_next(creature, None).unwrap().clone();
        assert_eq!((first.kind, first.ints.as_slice()), (14, &[640, 1, 0, 1][..]));
        world.complete(creature, 1);
        // Its end at the next step's head runs COMMAND_COMPLETE (36) at once: the script ran again and queued two more.
        world.step += 1;
        crate::scripting::events::end_finished_commands(&mut world);
        let done = world.take_delivered_now();
        assert_eq!(done.ran[0].2, 36);
        assert_eq!(done.log, ["3", "14"]);
        let next = world.start_next(creature, None).unwrap();
        assert_eq!((next.kind, next.floats.as_slice()), (13, &[2.5][..]));
    }

    /// GetStringLength (0x00657CC0): the popped string's size field ([ESP+0x18], the wide string's length), pushed as an
    /// int: UTF-16 code units, so a character past the BMP counts 2 and one in it 1, whatever its UTF-8 bytes.
    #[test]
    fn get_string_length_0x00657cc0_counts_utf16_units() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for (s, n) in [("abcd", 4), ("é", 1), ("日本", 2), ("😀", 2), ("a😀b", 4)] {
            assert_eq!(call(&mut world, module, GET_STRING_LENGTH, &[st(s)]), [I(n)], "{s}");
        }
    }

    /// GetStringLength (0x00657CC0): the empty string answers 0.
    #[test]
    fn get_string_length_0x00657cc0_answers_0_for_the_empty_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        assert_eq!(call(&mut world, module, GET_STRING_LENGTH, &[st("")]), [I(0)]);
    }

    /// GetStringLength (0x00657CC0): a failed pop (StackPopString 0x00657D0A; -639 at 0x00657D24), a value not a string or
    /// an empty stack, fails the script.
    #[test]
    fn get_string_length_0x00657cc0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_STRING_LENGTH;
        for ops in [
            vec![Op::Const(I(4)), Op::Action { command, args: 1 }, Op::Retn],
            vec![Op::Const(O(module)), Op::Action { command, args: 1 }, Op::Retn],
            vec![Op::Action { command, args: 1 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetStringLength (0x00657CC0): one int pushed (StackPushInteger 0x00657D36), the string consumed, the stack under it
    /// as it was.
    #[test]
    fn get_string_length_0x00657cc0_pushes_one_int() {
        let mut world = World::default();
        let module = world.module();
        let stack = run_ops(
            &mut world,
            module,
            vec![
                Op::Const(F(1.5)),
                Op::Const(st("xyz")),
                Op::Action {
                    command: GET_STRING_LENGTH,
                    args: 1,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [F(1.5), I(3)]);
    }

    /// FloatToString run on a stack (the last cell on top) with three arguments: its answer and the stack it leaves.
    fn float_to_string_command(stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut world = World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let answer = Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            crate::scripting::commands::names::FLOAT_TO_STRING,
            3,
        );
        (answer, machine.stack().to_vec())
    }

    /// The string FloatToString pushes for a float, a width and a count of decimals.
    fn float_to_string_text(f: f32, width: i32, decimals: i32) -> String {
        let (answer, stack) = float_to_string_command(&[I(decimals), I(width), F(f)]);
        assert_eq!(answer, Ok(()));
        match &stack[..] {
            [Value::String(s)] => s.to_string(),
            other => panic!("FloatToString left {other:?}"),
        }
    }

    /// An infinity's digits are `$I10_OUTPUT`'s "1#INF" (0x009071FF), the point after the '1': padded with '0' past the
    /// name, and where the precision cuts it the last character kept is raised by one if the next is '5' or more, as a
    /// digit is ('F' raises 'N' to 'O', 'N' raises 'I' to 'J', 'I' raises '#' to '$'; '#' raises nothing).
    #[test]
    fn float_to_string_0x00669100_writes_an_infinity_as_the_crt_names_it() {
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 6), "1.#INF00");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 4), "1.#INF");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 3), "1.#IO");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 2), "1.#J");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 1), "1.$");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 0), "1");
        assert_eq!(float_to_string_text(f32::NEG_INFINITY, 0, 6), "-1.#INF00");
        assert_eq!(float_to_string_text(f32::INFINITY, 10, 4), "    1.#INF");
    }

    /// A NaN's digits (0x009071FF): "1#IND" for the x87's indefinite (the sign and the quiet bit alone, 0x00907302),
    /// "1#QNAN" for any other, a signalling one too (the `FLD` at 0x00669218 quiets it).
    #[test]
    fn float_to_string_0x00669100_writes_a_nan_as_the_crt_names_it() {
        let indefinite = f32::from_bits(X87_INDEFINITE);
        assert_eq!(float_to_string_text(indefinite, 0, 6), "-1.#IND00");
        assert_eq!(float_to_string_text(indefinite, 0, 4), "-1.#IND");
        assert_eq!(float_to_string_text(indefinite, 0, 3), "-1.#IO");
        let quiet = f32::from_bits(0x7FC0_0000);
        assert_eq!(float_to_string_text(quiet, 0, 6), "1.#QNAN0");
        assert_eq!(float_to_string_text(quiet, 0, 4), "1.#QNB");
        assert_eq!(float_to_string_text(quiet, 0, 2), "1.#R");
        assert_eq!(float_to_string_text(f32::from_bits(0xFFC0_0001), 0, 5), "-1.#QNAN");
        assert_eq!(float_to_string_text(f32::from_bits(0x7F80_0001), 0, 5), "1.#QNAN");
    }

    /// `ScriptCommand::FLOATTOSTRING` (0x00669100): the float, then the width, then the decimals popped (0x00669157,
    /// 0x00669193, 0x006691A7), and one string pushed (0x0066923B).
    #[test]
    fn float_to_string_0x00669100_pops_float_width_decimals_and_pushes_the_text() {
        let (answer, stack) = float_to_string_command(&[I(7), I(1), I(6), F(2.25)]);
        assert!(answer.is_ok());
        assert_eq!(stack, [I(7), Value::String(Arc::from("   2.3"))]);
    }

    /// 0x006691B4-0x006691C6: the width is held to 0..=18.
    #[test]
    fn float_to_string_0x00669100_clamps_the_width() {
        let widest = FLOAT_TO_STRING_MAX_WIDTH as usize;
        assert_eq!(float_to_string_text(1.0, 25, 0), format!("{:>widest$}", "1"));
        assert_eq!(float_to_string_text(1.0, 25, 0).len(), widest);
        assert_eq!(float_to_string_text(1.0, -5, 2), "1.00");
    }

    /// 0x006691CE-0x006691E0: the decimals are held to 0..=9; none writes no point.
    #[test]
    fn float_to_string_0x00669100_clamps_the_decimals() {
        let most = FLOAT_TO_STRING_MAX_DECIMALS as usize;
        assert_eq!(
            float_to_string_text(0.5, 0, 12),
            format!("0.{}", "5".to_owned() + &"0".repeat(most - 1))
        );
        assert_eq!(float_to_string_text(1.0, 0, -3), "1");
    }

    /// The `%Nf` field: right-aligned with spaces, a longer text written whole, a width of 0 padding nothing.
    #[test]
    fn float_to_string_0x00669100_right_aligns_in_the_width() {
        assert_eq!(float_to_string_text(1.5, 6, 2), "  1.50");
        assert_eq!(float_to_string_text(123.25, 2, 2), "123.25");
        assert_eq!(float_to_string_text(1.5, 0, 1), "1.5");
    }

    /// The CRT's `__fptostr` (0x00903479) rounds by the next digit alone, 5 or more away from zero: a tie rounds up.
    #[test]
    fn float_to_string_0x00669100_rounds_a_tie_away_from_zero() {
        assert_eq!(float_to_string_text(0.5, 0, 0), "1");
        assert_eq!(float_to_string_text(2.5, 0, 0), "3");
        assert_eq!(float_to_string_text(0.125, 0, 2), "0.13");
        assert_eq!(float_to_string_text(-0.5, 0, 0), "-1");
    }

    /// `_fltout2` takes [`CRT_SIGNIFICANT_DIGITS`] digits of the double: 1e20 as a float is 100000002004087734272, written
    /// with zeros past its 17th digit.
    #[test]
    fn float_to_string_0x00669100_writes_zeros_past_17_digits() {
        assert_eq!(CRT_SIGNIFICANT_DIGITS, 17);
        assert_eq!(float_to_string_text(1e20, 0, 0), "100000002004087730000");
    }

    /// The sign is the sign bit's: a negative value rounding to nothing keeps its '-'.
    #[test]
    fn float_to_string_0x00669100_keeps_the_sign_of_a_negative_rounding_to_nothing() {
        assert_eq!(float_to_string_text(-0.001, 0, 2), "-0.00");
    }

    /// A carry through every digit kept adds a place, also from no digit kept at all.
    #[test]
    fn float_to_string_0x00669100_carries_into_a_new_place() {
        assert_eq!(float_to_string_text(9.996, 0, 2), "10.00");
        assert_eq!(float_to_string_text(0.006, 0, 2), "0.01");
    }

    /// 0x0066915E, 0x0066919A, 0x006691AE: a pop of the wrong type fails the command (-639), and no string is pushed.
    #[test]
    fn float_to_string_0x00669100_fails_on_a_wrong_type_and_pushes_nothing() {
        for stack in [
            vec![I(1), I(6), I(3)],
            vec![I(1), F(6.0), F(2.0)],
            vec![F(1.0), I(6), F(2.0)],
        ] {
            let (answer, left) = float_to_string_command(&stack);
            assert!(answer.is_err(), "{stack:?}");
            assert!(!left.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60, CALL EDX at 0x0064DD81): a command with a handler runs it, and
    /// what the handler pushed is the script's to go on with.
    #[test]
    fn execute_command_0x0064dd60_runs_the_handler() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("abcd")));
        Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            crate::scripting::commands::names::GET_STRING_LENGTH,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(4)]);
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::scripting::commands::machine::tests_support::script_command_tests::{
        float_of, float_to_int, int_to_string, run_action, text,
    };
    use crate::scripting::commands::names::{FLOAT_TO_INT, INT_TO_FLOAT, INT_TO_STRING, STRING_TO_INT};
    use crate::scripting::value::Value;

    /// `ScriptCommand::StringToInt` (0x0064F510) run on one string: the int it pushes.
    fn string_to_int(s: &str) -> i32 {
        let (result, stack, _) = run_action(STRING_TO_INT, vec![text(s)], 1);
        result.unwrap();
        match stack[..] {
            [Value::Int(i)] => i,
            ref other => panic!("{other:?}"),
        }
    }

    /// A decimal string is read as its int, with its sign.
    #[test]
    fn string_to_int_0x0064f510_reads_a_decimal_int() {
        assert_eq!(string_to_int("42"), 42);
        assert_eq!(string_to_int("-17"), -17);
        assert_eq!(string_to_int("+5"), 5);
        assert_eq!(string_to_int("0"), 0);
    }

    /// `wcstol` (0x004C0950) skips leading blanks and stops at the first character that is no digit.
    #[test]
    fn string_to_int_0x0064f510_skips_blanks_and_ignores_what_follows_the_digits() {
        assert_eq!(string_to_int("  12abc"), 12);
        assert_eq!(string_to_int("\t\n-8"), -8);
        assert_eq!(string_to_int("3.9"), 3);
        assert_eq!(string_to_int("7 8"), 7);
    }

    /// Base 0 (`PUSH 0x0` at 0x004C0975): `0x`/`0X` reads hex, a leading 0 octal, so "09" stops at the 9.
    #[test]
    fn string_to_int_0x0064f510_takes_the_base_from_the_prefix() {
        assert_eq!(string_to_int("0x1F"), 31);
        assert_eq!(string_to_int("0XfF"), 255);
        assert_eq!(string_to_int("-0x10"), -16);
        assert_eq!(string_to_int("010"), 8);
        assert_eq!(string_to_int("09"), 0);
    }

    /// No digits is 0, the empty string included; nothing reports the failure.
    #[test]
    fn string_to_int_0x0064f510_of_no_digits_is_zero() {
        for s in ["", "abc", "-", "+", "x5", " ", "--5"] {
            assert_eq!(string_to_int(s), 0, "{s:?}");
        }
    }

    /// Past a 32-bit long the value is clamped to its end, never wrapped; i32::MIN itself is read exactly.
    #[test]
    fn string_to_int_0x0064f510_clamps_past_the_long_range() {
        assert_eq!(string_to_int("2147483647"), i32::MAX);
        assert_eq!(string_to_int("2147483648"), i32::MAX);
        assert_eq!(string_to_int("99999999999999999999999"), i32::MAX);
        assert_eq!(string_to_int("-2147483648"), i32::MIN);
        assert_eq!(string_to_int("-2147483649"), i32::MIN);
        assert_eq!(string_to_int("0xFFFFFFFF"), i32::MAX);
    }

    /// One string popped, one int pushed (StackPushInteger at 0x0064F587); the cell below is left as it was.
    #[test]
    fn string_to_int_0x0064f510_pushes_one_int_and_leaves_the_cell_below() {
        let (result, stack, _) = run_action(STRING_TO_INT, vec![text("below"), text("12")], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Int(12)]);
    }

    /// A top that is not a string fails StackPopString (0x0064F55A): the command fails (-0x27F at 0x0064F574) and pushes
    /// no int.
    #[test]
    fn string_to_int_0x0064f510_of_a_cell_that_is_not_a_string_fails_and_pushes_nothing() {
        for top in [Value::Float(12.0), Value::Object(7)] {
            let (result, stack, _) = run_action(STRING_TO_INT, vec![top.clone()], 1);
            assert!(result.is_err(), "{top:?}");
            assert!(
                !stack.iter().any(|v| matches!(v, Value::Int(_))),
                "no int pushed: {stack:?}"
            );
        }
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): the int popped (StackPopInteger at 0x0064F3AD) is pushed as the same
    /// value in a float (FILD 0x0064F3C1, StackPushFloat at 0x0064F3D6); the cell below the argument is left as it was.
    #[test]
    fn inttofloat_0x0064f3a0_pushes_the_int_as_a_float() {
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(7)], 1), 7.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(-3)], 1), -3.0);
        let (result, stack, _) = run_action(INT_TO_FLOAT, vec![text("below"), Value::Int(12)], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Float(12.0)]);
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): an int past a float's 24 bits is rounded to the nearest float, a tie to
    /// the even one, by the `FSTP float ptr` at 0x0064F3CB.
    #[test]
    fn inttofloat_0x0064f3a0_rounds_a_wide_int_to_nearest_even() {
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_217)], 1), 16_777_216.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_219)], 1), 16_777_220.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_221)], 1), 16_777_220.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(i32::MAX)], 1), 2_147_483_648.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(i32::MIN)], 1), -2_147_483_648.0);
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): FILD of 0 is +0.0, not -0.0.
    #[test]
    fn inttofloat_0x0064f3a0_zero_is_positive_zero() {
        let f = float_of(INT_TO_FLOAT, vec![Value::Int(0)], 1);
        assert_eq!(f.to_bits(), 0.0f32.to_bits());
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): a failed StackPopInteger (`JNZ` at 0x0064F3B4 not taken) returns -0x27F
    /// at 0x0064F3B6 with nothing pushed: the script fails, on an empty stack or a top cell that is not an int.
    #[test]
    fn inttofloat_0x0064f3a0_fails_when_no_int_is_on_top() {
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![Value::Float(2.0)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![text("2")], 1);
        assert!(result.is_err());
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): the float popped (StackPopFloat at 0x0064F3FB) is cut toward zero
    /// (`_ftol2_sse` 0x008E34F0, CVTTSD2SI at 0x008E3505) and pushed (StackPushInteger at 0x0064F41C); the cell below is kept.
    #[test]
    fn floattoint_0x0064f3f0_truncates_toward_zero() {
        assert_eq!(float_to_int(2.9), 2);
        assert_eq!(float_to_int(-2.9), -2);
        assert_eq!(float_to_int(0.5), 0);
        assert_eq!(float_to_int(-0.5), 0);
        let (result, stack, _) = run_action(FLOAT_TO_INT, vec![text("below"), Value::Float(7.75)], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Int(7)]);
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): a failed StackPopFloat (`JNZ` at 0x0064F402 not taken) returns -0x27F at
    /// 0x0064F404 with nothing pushed: the script fails, on an empty stack or a top cell that is not a float.
    #[test]
    fn floattoint_0x0064f3f0_fails_when_no_float_is_on_top() {
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![Value::Int(2)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![text("2.0")], 1);
        assert!(result.is_err());
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): the int popped (StackPopInteger at 0x0064F48A) is written as plain decimal
    /// digits (ForScript_IntToString 0x004C2B10) and pushed as one string (StackPushString at 0x0064F4C4); the cell below
    /// is kept.
    #[test]
    fn inttostring_0x0064f440_pushes_the_plain_decimal_digits() {
        assert_eq!(int_to_string(0), [text("0")]);
        assert_eq!(int_to_string(42), [text("42")]);
        assert_eq!(int_to_string(1000000), [text("1000000")]);
        let (result, stack, _) = run_action(INT_TO_STRING, vec![Value::Float(1.0), Value::Int(9)], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Float(1.0), text("9")]);
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): a failed StackPopInteger (`JNZ` at 0x0064F491 not taken) returns -0x27F at
    /// 0x0064F4A4 with nothing pushed: the script fails, on an empty stack or a top cell that is not an int.
    #[test]
    fn inttostring_0x0064f440_fails_when_no_int_is_on_top() {
        let (result, _, _) = run_action(INT_TO_STRING, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_STRING, vec![Value::Float(3.0)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_STRING, vec![text("3")], 1);
        assert!(result.is_err());
    }
}
