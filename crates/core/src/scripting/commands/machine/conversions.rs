//! The conversion script commands' handlers (IntToFloat to FloatToString, GetStringLength), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::{Functions, float_to_string};
use crate::scripting::strings::text;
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

    /// `ScriptCommand::StringToInt` (0x0064F510), the handler of both StringToInt (0x33) and HexStringToInt (0x3A): the
    /// int the string starts with as `wcstol` with base 0 reads it (`ForScript_StringToInt` 0x004C0950), so a string
    /// without "0x" is read as decimal by either.
    pub(in crate::scripting::commands) fn string_to_int(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.push(Value::Int(crate::scripting::strings::wcstol(&s)));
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
    use crate::scripting::commands::machine::tests_support::tests::Table;
    use crate::scripting::commands::names::{
        ADD_COMMAND, COMMAND_PLAY_ANIMATION, COMMAND_WAIT, GET_COMMAND_QUEUE_SIZE, GET_CURRENT_EVENT,
        GET_EVENT_INTEGER, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::dispatch;
    use crate::scripting::events::{EventData, Queued};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    #[test]
    fn commands_queued_carried_out_and_completed() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 0.0));
        world.script_state_mut(creature).unwrap().script = "creature_core".into();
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
            at: 0,
            event: spawn,
            script: None,
        });
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["2", "0"]);
        // The host takes the first command: the animation, with its arguments as given.
        let first = world.start_next(creature, &crate::game::NoTables).unwrap().clone();
        assert_eq!((first.kind, first.ints.as_slice()), (14, &[640, 1, 0, 1][..]));
        world.complete(&crate::game::NoTables, creature, 1);
        // Its end at the next step's head runs COMMAND_COMPLETE (36) at once: the script ran again and queued two more.
        crate::scripting::events::end_finished_commands(&mut world, &crate::game::NoTables);
        let done = world.take_delivered_now();
        assert_eq!(done.ran[0].2, 36);
        assert_eq!(done.log, ["3", "14"]);
        let next = world.start_next(creature, &crate::game::NoTables).unwrap();
        assert_eq!((next.kind, next.floats.as_slice()), (13, &[2.5][..]));
    }
}
