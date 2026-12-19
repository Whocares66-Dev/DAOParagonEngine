//! The machine's own script commands' handlers (Deprecated_ExecuteScript, Random, IsPackageLoaded, RequestTarget), each
//! a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_string;
use crate::scripting::delivery;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // COMMAND_ISPACKAGELOADED, registered by the exe but not in script.ldf: pops the package's name and pushes
    // whether it is loaded (0x006657B0 → 0x005FBC10 on the ModuleResourceManager, `[app+0xC0]`; DAOLib
    // dev/script_commands/item_prop.md): whether the name, in any ASCII case, is in the RUNNING CAMPAIGN's .cif
    // CampaignCIFPackagesList (+0x84, filled by LoadModuleResources 0x005FCE80 at 0x005FD8E1; core's
    // Campaign::packages), NOT from the add-ins (GetPRCEnabled 828 is the add-in test). Single Player lists none,
    // so it answers 0 there.
    // The handler pops the one string whatever the call's count (StackPopString at 0x006657F9; no argc is read).
    pub(in crate::scripting::commands) fn is_package_loaded(&self, m: &mut Machine) -> Result<(), String> {
        let name = m.pop_string()?;
        m.push(Value::Int(self.game.world.is_package_loaded(&name).into()));
        Ok(())
    }

    // COMMAND_REQUESTTARGET (`ScriptCommand::REQUESTTARGET` 0x00664840; its only caller is vgk400ar_siege_ext_a,
    // twice): pops an int (the target-type mask), two floats (the first the aim's radius; the second unused by
    // `BeginScriptTargeting`), an int (the event number), an object (the event's recipient) and, with more than four
    // arguments, a string. In the explore (0) or combat (1) mode alone (0x00664933; not the conversation mode) it
    // begins the script aim (`GameModeExplore::BeginScriptTargeting` 0x0070BB70) with OBJECT_SELF as the caller, before
    // it returns. The command pushes nothing.
    pub(in crate::scripting::commands) fn request_target(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let target_type = m.pop_int()?;
        let radius = m.pop_float()?;
        let _unused = m.pop_float()?;
        let event = m.pop_int()?;
        let receiver = m.pop_object()?;
        let text = opt_string(m, args, 5)?.to_string();
        let caller = m.caller;
        let mode = self.game.world.game_mode_controller().mode();
        self.game
            .world
            .input_mut()
            .aim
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
        // `CClientExoApp::GetGameObjectById` (0x005D5840) does not hold the party object.
        let target = if self.game.world.get(target).is_some_and(|o| o.kind != ObjectType::Party) {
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
        let result = delivery::nested(&mut self.game, None, |inner| {
            let mut machine = Machine::default();
            // OBJECT_SELF is valid for a target found and not for none (`RunScript(copy, objectId, true)` and
            // `RunScript(copy, -1, false)`), which is the machine's own answer for a caller.
            machine.caller = target;
            machine.run_as(&script, &name, inner)
        });
        // EXECUTESCRIPT drops RunScript's answer (the CALL at 0x00653EA8, EAX unread before `XOR EAX,EAX` at
        // 0x00653ECC): a script that aborts ends alone, and the caller goes on. Its error is a note for the host's log,
        // as an event script's is (`run_event_script`).
        if let Err(e) = result {
            self.game.note(format!("Deprecated_ExecuteScript {name}: {e}"));
        }
        Ok(())
    }

    // Random 0x0064EAB0 (random.rs: n = 0 answers 0 with no draw, else the next word modulo n).
    pub(in crate::scripting::commands) fn random_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let below = m.pop_int()?;
        let n = self.game.world.random_below(below);
        m.push(Value::Int(n));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::scripting::commands::names::{
        DEPRECATED_EXECUTE_SCRIPT, GET_CURRENT_SCRIPT_NAME, GET_CURRENT_SCRIPT_RESOURCE, PRINT_OBJECT, PRINT_STRING,
        RESOURCE_TO_STRING,
    };
    use crate::scripting::contract_tests::{Book, Given, action, i, run_given, s};
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::world;

    /// `Deprecated_ExecuteScript` (`0x00653DE0`): `CClientExoApp::GetGameObjectById` does not hold `CCParty`, so
    /// targeting the party object runs with `OBJECT_SELF == OBJECT_INVALID` (`self_valid == false`).
    #[test]
    fn deprecated_execute_script_0x00653de0_rejects_party_as_invalid_self() {
        let (mut w, _) = world();
        let hero = w.hero();
        let party = w.party();
        let probe = vec![i(0), Op::SelfObject, action(PRINT_OBJECT, 2), Op::Retn];
        let mut book = Book::default().with("probe", probe);

        for (target, expected) in [(party, OBJECT_INVALID), (hero, hero)] {
            let ops = vec![
                Op::Const(Value::Object(target)),
                s("probe"),
                action(DEPRECATED_EXECUTE_SCRIPT, 2),
                Op::Retn,
            ];
            let ran = run_given(
                &mut w,
                hero,
                ops,
                Given {
                    book: Some(&mut book),
                    ..Given::default()
                },
            );
            assert!(ran.ok(), "{:?}", ran.result);
            assert_eq!(ran.printed, [format!("{expected:x}")], "target {target}");
        }
    }

    /// `Deprecated_ExecuteScript` preserves caller script name casing in `GetCurrentScriptName` /
    /// `GetCurrentScriptResource` (`CVirtualMachine::LoadScript` `0x00A2DC10`) even when loaded from a lowercase cache.
    #[test]
    fn deprecated_execute_script_preserves_caller_script_name_casing() {
        struct CaseInsensitive(Arc<Script>);

        impl Scripts for CaseInsensitive {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                name.eq_ignore_ascii_case(&self.0.name).then(|| Arc::clone(&self.0))
            }
        }

        let (mut w, _) = world();
        let hero = w.hero();
        let probe = Arc::new(Script::assemble(
            "probe",
            vec![
                i(0),
                action(GET_CURRENT_SCRIPT_NAME, 0),
                action(PRINT_STRING, 2),
                i(0),
                action(GET_CURRENT_SCRIPT_RESOURCE, 0),
                action(RESOURCE_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ],
        ));
        let mut scripts = CaseInsensitive(probe);
        let ops = vec![
            Op::Const(Value::Object(hero)),
            s("PrObE"),
            action(DEPRECATED_EXECUTE_SCRIPT, 2),
            Op::Retn,
        ];
        let outer = Arc::new(Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        let result = machine.run(&outer, &mut f);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(f.game.take_printed(), ["PrObE", "PrObE.ncs"]);
    }
}
