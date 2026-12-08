//! The printing and logging script commands' handlers (PrintInteger to PrintToLogWindow, Probe), each a slot of the
//! exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::machine::helpers::opt_string;
use crate::scripting::commands::{Functions, float_to_string};
use crate::scripting::machine::Machine;

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // PrintToLogWindow (handler 0x0064E370): pops the text (0x0064E3BA), and the prefix only with a second argument; it
    // shows nothing (the log line here is Paragon's trace). A failed pop is the script's -639.
    // `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230) is the same body on the client's machine: the text popped
    // (0x006D4280), the prefix with 2 arguments or more (`CMP nArgs,2 / JL`, 0x006D4292-0x006D42A2; the pop at
    // 0x006D42AF), a failed pop -639 (0x006D42DC), else 0 (0x006D434C). Left of it: the `GUI::PrintToLogWindowMessage`
    // (text, prefix, true; 0x006D42F3) it sends to the GUI system (0x006D430E). No handler is filed for that class (its
    // class info 0x00BF6EB0 is named by its own GetType and InitType alone), and the one for its parent `GUIMessage` is
    // `GameModeController`'s (0x006405D0), not the receiver's; the GUI system's catch-all for `Message` (0x00523920,
    // filed by 0x00523CF0) passes it to its `ScaleformManager` (+0x120, set at 0x00523E3B), whose handlers are the
    // movie and cursor messages' alone: the lookup (`MessageRegistry::Find` 0x004D82A0) finds none there. Nothing is
    // drawn or stored. Left too: its slot in the client's own table, 41 (0x006DB633,
    // `CClientVirtualMachineCommands::InitializeCommands` 0x006DB420). Paragon runs every script on the one machine, by
    // script.ldf's numbers, where this is 82.
    pub(in crate::scripting::commands) fn print_to_log_window(
        &mut self,
        m: &mut Machine,
        args: u8,
    ) -> Result<(), String> {
        let s = m.pop_string()?; // 0x0064E3BA
        // 0x0064E370: `CMP argcount,2 / JL` at 0x0064E3D6 skips the second StackPopString (0x0064E3E3).
        opt_string(m, args, 2)?;
        self.game.print(s.to_string());
        Ok(())
    }

    // SendGameEventRunDatabase (handler 0x0064E4E0): pops, each with its type checked (a failed pop is -639), an int,
    // two objects, two ints and two strings, and a third string only with 8 arguments or more; else the exe fills a
    // default string. It sends nothing, the game's telemetry.
    pub(in crate::scripting::commands) fn send_game_event_run_database(
        &self,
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
        // 0x0064E4E0: `CMP argcount,8 / JL` at 0x0064E64D skips the eighth pop (0x0064E65E); a failed pop leaves by the
        // error exit at 0x0064E6E9 (the pop's `?` here).
        opt_string(m, args, 8)?;
        Ok(())
    }

    // PrintInteger 0x0064DF50: pops the value, then bPrepend; the exe writes nothing (the log line here is Paragon's
    // trace).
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
        // Paragon's own trace, the id in hex; the exe writes nothing (ObjectToString would give it as `%d`).
        let o = m.pop_object()?;
        m.pop_int()?;
        self.game.print(format!("{o:x}"));
        Ok(())
    }

    // PrintVector 0x0064E1F0: pops the vector and bPrepend, nothing else.
    pub(in crate::scripting::commands) fn print_vector(&mut self, m: &mut Machine) -> Result<(), String> {
        // Paragon's own trace, to three places; the exe writes nothing (VectorToString would give `%f`).
        let v = m.pop_vector()?;
        m.pop_int()?;
        self.game.print(format!("{:.3} {:.3} {:.3}", v.x, v.y, v.z));
        Ok(())
    }

    // Probe 0x0064E8B0: pops the string, then the float (0x0064E8F0), and uses neither: no log line, no state.
    pub(in crate::scripting::commands) fn probe(&self, m: &mut Machine) -> Result<(), String> {
        m.pop_string()?;
        m.pop_float()?;
        Ok(())
    }
}
