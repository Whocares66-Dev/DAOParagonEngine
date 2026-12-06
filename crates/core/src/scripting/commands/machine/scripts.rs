//! The machine's own script commands' handlers (Deprecated_ExecuteScript, Random, IsPackageLoaded, RequestTarget), each
//! a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::delivery;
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

    // COMMAND_REQUESTTARGET (`ScriptCommand::REQUESTTARGET` 0x00664840; its only caller is vgk400ar_siege_ext_a,
    // twice): pops an int (the target-type mask), two floats (the first the aim's radius; the second unused by
    // `BeginScriptTargeting`), an int (the event number), an object (the event's recipient) and, with more than four
    // arguments, a string. In the explore (0) or combat (1) mode alone (0x00664933; not the conversation mode) it
    // begins the script aim (`GameModeExplore::BeginScriptTargeting` 0x0070BB70) with OBJECT_SELF as the caller; the
    // host begins it from the request. The command pushes nothing.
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
        let mode = self.game.world.game_mode_controller().mode();
        self.game
            .world
            .interface_mut()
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
        let result = delivery::nested(&mut self.game, None, |inner| {
            let mut machine = Machine::default();
            machine.caller = target;
            machine.run(&script, inner)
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
