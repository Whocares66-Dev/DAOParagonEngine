//! The machine's own script commands' handlers (Deprecated_ExecuteScript, Random, IsPackageLoaded, RequestTarget), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    // COMMAND_ISPACKAGELOADED, registered by the exe but not in script.ldf: pops the package's name and pushes
    // whether it is loaded (0x006657B0 → 0x005FBC10 on the ModuleResourceManager, `[app+0xC0]`; DAOLib
    // dev/script_commands/item_prop.md): whether the name, in any ASCII case, is in the RUNNING CAMPAIGN's .cif
    // CampaignCIFPackagesList (+0x84, filled by LoadModuleResources 0x005FCE80 at 0x005FD8E1; core's
    // Campaign::packages), NOT from the add-ins (GetPRCEnabled 828 is the add-in test). Single Player lists none,
    // so it answers 0 there.
    // The handler pops the one string whatever the call's count (StackPopString at 0x006657F9; no argc is read).
    pub(in crate::scripting::commands) fn is_package_loaded(&mut self, m: &mut Machine) -> Result<(), String> {
        let name = m.pop_string()?;
        m.push(Value::Int(self.game.world.is_package_loaded(&name).into()));
        Ok(())
    }

    // COMMAND_REQUESTTARGET (`ScriptCommand::REQUESTTARGET` 0x00664840; its only caller is vgk400ar_siege_ext_a, twice): pops an int
    // (the target-type mask), two floats (the first the aim's radius; the second unused by `BeginScriptTargeting`), an int
    // (the event number), an object (the event's recipient) and, with more than four arguments, a string. In the explore
    // (0) or combat (1) mode alone (0x00664933; not the conversation mode) it begins the script aim
    // (`GameModeExplore::BeginScriptTargeting` 0x0070BB70) with OBJECT_SELF as the caller; the host begins it from the
    // request. The command pushes nothing.
    pub(in crate::scripting::commands) fn request_target(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let target_type = m.pop_int()?;
        let radius = m.pop_float()?;
        let _unused = m.pop_float()?;
        let event = m.pop_int()?;
        let receiver = m.pop_object()?;
        let text = if args > 4 {
            m.pop_string()?.to_string()
        } else {
            String::new()
        };
        let caller = m.caller;
        let mode = self.game.world.game_mode_controller.mode();
        self.game
            .world
            .interface
            .request_target(mode, caller, target_type, radius, event, receiver, text);
        Ok(())
    }

    pub(in crate::scripting::commands) fn deprecated_execute_script(&mut self, m: &mut Machine) -> Result<(), String> {
        // Deprecated_ExecuteScript (0x00653DE0, DAOLib dev/script_commands/actionsys.md):
        // the script run at once, nested, with no event, the caller going on when it ends.
        // Its OBJECT_SELF is the target where that is an object; for one that is not, the
        // script still runs, OBJECT_SELF invalid (script.ldf's "will fail" is not so). An
        // empty name, or a script that does not load, runs nothing (RunScript returns at
        // once; the handler drops its EAX, going straight on to the strings' destructors at
        // 0x00653EAD). The name goes to RunScript (0x00A31E70) as popped,
        // nothing cut: its loader (0x00A2DC10) appends ".ncs" to it, so "x.ncs" misses.
        let name = m.pop_string()?;
        let target = m.pop_object()?;
        if name.is_empty() {
            return Ok(());
        }
        let target = if self.game.world.get(target).is_some() {
            target
        } else {
            OBJECT_INVALID
        };
        let scripts = self
            .game
            .scripts
            .as_deref_mut()
            .ok_or("Deprecated_ExecuteScript with no scripts to run")?;
        let Some(script) = scripts.load(&name) else {
            return Ok(());
        };
        let result = crate::scripting::delivery::nested(&mut self.game, None, |inner| {
            let mut machine = Machine::default();
            machine.caller = target;
            machine.run(&script, inner)
        });
        // EXECUTESCRIPT drops RunScript's answer (the CALL at 0x00653EA8, EAX unread before `XOR EAX,EAX` at
        // 0x00653ECC): a script that aborts ends alone, and the caller goes on. Its error is logged, as an
        // event script's is (`run_event_script`).
        if let Err(e) = result {
            self.game.print(format!("Deprecated_ExecuteScript {name}: {e}"));
        }
        Ok(())
    }

    // Random 0x0064EAB0 (random.rs: n = 0 answers 0 with no draw, else the next word modulo n).
    pub(in crate::scripting::commands) fn random_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let below = m.pop_int()?;
        let n = self.random(below);
        m.push(Value::Int(n));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::machine::tests_support::tests::{Table, execute_then_print, s, table};
    use crate::scripting::commands::names::IS_PACKAGE_LOADED;
    use crate::scripting::commands::names::{DEPRECATED_EXECUTE_SCRIPT, PRINT_STRING};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// Runs the ops then `IsPackageLoaded` with `args` arguments, the world's package list `packages`; the stack left.
    fn is_package_loaded(
        packages: &[&str],
        mut ops: Vec<Op>,
        args: u8,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut world = World::default();
        world.set_packages(packages.iter().map(|p| (*p).to_owned()));
        ops.push(Op::Action {
            command: IS_PACKAGE_LOADED,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(&mut world))?;
        Ok(machine.stack().to_vec())
    }

    /// ISPACKAGELOADED 0x006657B0: a listed package pushes 1 (0x00665837, 0x00665841).
    #[test]
    fn is_package_loaded_0x006657b0_a_listed_package_pushes_1() {
        let stack = is_package_loaded(&["alpha", "beta"], vec![s("beta")], 1).unwrap();
        assert_eq!(stack, [Value::Int(1)]);
    }

    /// A name not listed, or any name with no list, pushes 0 (ESI zeroed at 0x006657F2).
    #[test]
    fn is_package_loaded_0x006657b0_an_unlisted_name_pushes_0() {
        assert_eq!(
            is_package_loaded(&["alpha"], vec![s("gamma")], 1).unwrap(),
            [Value::Int(0)]
        );
        assert_eq!(is_package_loaded(&[], vec![s("alpha")], 1).unwrap(), [Value::Int(0)]);
        assert_eq!(is_package_loaded(&[], vec![s("")], 1).unwrap(), [Value::Int(0)]);
    }

    /// The name is matched as IsPackageLoaded (0x005FBC10) matches it: in any ASCII case, whole.
    #[test]
    fn is_package_loaded_0x006657b0_matches_in_any_ascii_case() {
        assert_eq!(
            is_package_loaded(&["Core_EP1"], vec![s("CORE_ep1")], 1).unwrap(),
            [Value::Int(1)]
        );
        assert_eq!(
            is_package_loaded(&["Core_EP1"], vec![s("core")], 1).unwrap(),
            [Value::Int(0)]
        );
    }

    /// One string popped whatever the count (0x006657F9, no argc read), one int pushed: what lay under it stays.
    #[test]
    fn is_package_loaded_0x006657b0_pops_one_string_and_pushes_one_int() {
        let ops = vec![Op::Const(Value::Int(7)), s("other"), s("alpha")];
        let stack = is_package_loaded(&["alpha"], ops.clone(), 1).unwrap();
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("other")), Value::Int(1)]);
        let stack = is_package_loaded(&["alpha"], ops, 2).unwrap();
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("other")), Value::Int(1)]);
    }

    /// A top of stack that is not a string fails the pop (0x00665800, -639 at 0x00665813) and pushes nothing.
    #[test]
    fn is_package_loaded_0x006657b0_a_non_string_fails() {
        assert!(is_package_loaded(&["alpha"], vec![Op::Const(Value::Int(1))], 1).is_err());
    }

    /// Each script run goes on with the world's random numbers: two runs, as two events would
    /// be, do not draw the same (each once drew the first number of one fixed seed).
    #[test]
    fn random_numbers_go_on_from_run_to_run() {
        let mut world = World::default();
        let first = crate::scripting::delivery::functions(&mut world).random_unit();
        let second = crate::scripting::delivery::functions(&mut world).random_unit();
        assert_ne!(first, second);
    }

    /// Deprecated_ExecuteScript runs the script with OBJECT_SELF invalid for a target that is
    /// not there, and nothing for a script that does not load (actionsys.md). A name with its
    /// extension does not load: the loader (0x00A2DC10) asks for "bark.ncs.ncs" (#44).
    #[test]
    fn a_script_executed_on_no_object() {
        let mut world = World::default();
        let mut scripts = table(&["bark"]);
        let script = |name: &str| {
            Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Object(0x1234)),
                    s(name),
                    Op::Action {
                        command: DEPRECATED_EXECUTE_SCRIPT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ))
        };
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        Machine::default().run(&script("bark"), &mut functions).unwrap();
        assert_eq!(functions.game.printed(), ["0bark", "ffffffff"]);
        functions.game.take_printed();
        Machine::default().run(&script("nothing"), &mut functions).unwrap();
        assert!(functions.game.printed().is_empty());
        Machine::default().run(&script("bark.ncs"), &mut functions).unwrap();
        assert!(functions.game.printed().is_empty());
    }

    /// The command pushes nothing, and what the nested script leaves on its stack does not reach the caller's (RunScript
    /// truncates back to its depth before the run, 0x00A3203F): the caller's cells under the arguments stay as they were.
    #[test]
    fn execute_script_0x00653de0_leaves_the_callers_stack_as_it_was() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let litter = Script::assemble(
            "litter",
            vec![Op::Const(Value::Int(99)), Op::Const(Value::Int(98)), Op::Retn],
        );
        let mut scripts = Table([("litter".to_owned(), Arc::new(litter))].into_iter().collect());
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(Value::Object(dog)),
                s("litter"),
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

    /// The machine has ten script slots (LoadScript 0x00A2DC10: the count at +0x64 raised, `CMP EAX,0xa` at 0x00A2DC53, -633
    /// past it): a script that executes itself runs in the nine slots under the first script's, the tenth load fails,
    /// RunScript answers 0 (`JNZ` at 0x00A31EEE) and each caller, the handler not reading that, goes on to its end.
    #[test]
    fn execute_script_0x00653de0_past_the_tenth_slot_runs_nothing_and_the_callers_go_on() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // again: Deprecated_ExecuteScript("again", dog), then a print of "back".
        let again = Script::assemble(
            "again",
            vec![
                Op::Const(Value::Object(dog)),
                s("again"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("back"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("again".to_owned(), Arc::new(again))].into_iter().collect());
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("again")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(
            functions.game.printed().iter().filter(|l| *l == "back").count(),
            9,
            "{:?}",
            functions.game.take_printed()
        );
        assert_eq!(functions.game.printed().last().map(String::as_str), Some("after"));
    }

    /// LoadScript (0x00A2DC10) lowers the count it raised whenever a load is refused (0x00A2DCE4) and as each run ends: after
    /// a run that met the ten-slot limit, the next run has all ten again, and its self-executing script nests nine times
    /// as the first did.
    #[test]
    fn load_script_0x00a2dc10_a_refused_load_leaves_the_slots_for_the_next_run() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let again = Script::assemble(
            "again",
            vec![
                Op::Const(Value::Object(dog)),
                s("again"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("back"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("again".to_owned(), Arc::new(again))].into_iter().collect());
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("again")));
        for _ in 0..2 {
            functions.game.take_printed();
            Machine::default().run(&script, &mut functions).unwrap();
            assert_eq!(
                functions.game.printed().iter().filter(|l| *l == "back").count(),
                9,
                "{:?}",
                functions.game.take_printed()
            );
        }
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::scripting::commands::machine::tests_support::script_command_tests::{run_action, run_command, text};
    use crate::scripting::commands::names::RANDOM;
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use std::sync::Arc;

    /// RANDOMFLOAT (0x0064EB20) pops nothing and pushes one float (CALL StackPushFloat at 0x0064EB5D), the world's
    /// RandomFloat stream's next: a cell beneath stays, and two calls go on along the stream.
    #[test]
    fn random_float_0x0064eb20_pops_nothing_and_pushes_the_streams_next_float() {
        use crate::scripting::commands::names::RANDOM_FLOAT;
        let mut world = World::default();
        let mut expected = world.random;
        let stack = run_command(
            &mut world,
            OBJECT_INVALID,
            vec![
                Op::Const(I(7)),
                Op::Action {
                    command: RANDOM_FLOAT,
                    args: 0,
                },
                Op::Action {
                    command: RANDOM_FLOAT,
                    args: 0,
                },
            ],
        );
        let (first, second) = (expected.unit(), expected.unit());
        assert_eq!(stack, vec![I(7), F(first), F(second)]);
        assert_eq!(
            world.random, expected,
            "the world's stream is left where the two draws put it"
        );
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): n = 0 draws nothing; a negative n divides the next word by 2^32 - |n| unsigned
    /// (0x0064EAEA) and negates the remainder (0x0064EAF2), the draw consumed.
    #[test]
    fn random_0x0064eab0_negative_n_draws_and_negates() {
        let mut world = World::default();
        let mut twin = world.random;
        let word = twin.next_word();
        let ops = vec![
            Op::Const(Value::Int(-10)),
            Op::Action {
                command: RANDOM,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
        let expected = ((word % (-10i32 as u32)) as i32).wrapping_neg();
        assert_eq!(machine.stack(), [Value::Int(expected)]);
        assert_eq!(world.random.next_word(), twin.next_word(), "exactly one word was drawn");
        let (_, stack, _) = run_action(RANDOM, vec![Value::Int(0)], 1);
        assert_eq!(stack, [Value::Int(0)]);
    }

    /// Runs `Random(n)` on `world`, answering the stack it leaves.
    fn run_random(world: &mut World, n: i32) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Int(n)),
            Op::Action {
                command: RANDOM,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
        machine.stack().to_vec()
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): n = 0 skips the generator (`JZ 0x0064eaf4` at 0x0064EAD6) and pushes the
    /// zeroed ESI (0x0064EABD): the engine's next word is still the one it would have been.
    #[test]
    fn random_0x0064eab0_zero_answers_zero_and_draws_nothing() {
        let mut world = World::default();
        let mut twin = world.random;
        assert_eq!(run_random(&mut world, 0), [Value::Int(0)]);
        assert_eq!(world.random.next_word(), twin.next_word(), "no word was drawn");
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): a positive n draws one word of the engine's RandomGenerator (Next 0x004E7050)
    /// and pushes its remainder by n (`DIV ECX` at 0x0064EAEA, EDX kept), each call drawing the next word.
    #[test]
    fn random_0x0064eab0_positive_n_is_the_next_word_modulo_n() {
        let mut world = World::default();
        let mut twin = world.random;
        for n in [1, 2, 6, 100, 7919, i32::MAX] {
            let word = twin.next_word();
            assert_eq!(
                run_random(&mut world, n),
                [Value::Int((word % n as u32) as i32)],
                "Random({n})"
            );
        }
        assert_eq!(world.random.next_word(), twin.next_word(), "one word drawn per call");
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): i32::MIN is 0x80000000 to the unsigned `DIV` (0x0064EAEA), so the remainder is
    /// the word's low 31 bits, then negated (0x0064EAF2): never positive.
    #[test]
    fn random_0x0064eab0_most_negative_n_negates_the_low_31_bits() {
        let mut world = World::default();
        let mut twin = world.random;
        for _ in 0..8 {
            let word = twin.next_word();
            let expected = -((word & 0x7FFF_FFFF) as i32);
            assert_eq!(run_random(&mut world, i32::MIN), [Value::Int(expected)]);
        }
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): one int popped (StackPopInteger at 0x0064EABF), one int pushed
    /// (StackPushInteger at 0x0064EAFB); the cell below the argument is left as it was.
    #[test]
    fn random_0x0064eab0_pops_one_int_and_pushes_one() {
        let (result, stack, _) = run_action(RANDOM, vec![text("below"), Value::Int(5)], 1);
        result.unwrap();
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], text("below"));
        assert!(matches!(stack[1], Value::Int(0..=4)), "{:?}", stack[1]);
    }
}
