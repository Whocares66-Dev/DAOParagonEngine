//! The script commands' handlers of the game's own state (the game mode, the difficulty, the timer, the trace log,
//! ToString, GetArraySize), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::game::SCRIPT_LOG_CHANNEL;
use std::sync::Arc;

/// The microseconds of a millisecond, by which the real clock's reading is made `GetTickCount`'s unit.
const MICROSECONDS_PER_MS: i64 = 1000;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    pub(crate) fn command_to_string(&self, m: &mut Machine) -> Result<(), String> {
        // ToString 0x00668F30: an int as "%ld", a float as "%f" (six decimals, cut at 30 characters;
        // `ForScript_FloatToString` 0x004C2B80), an object as its tag (the `CCObject`'s +0xB8 string, read at
        // 0x00669037); any other type, a string too, is the text below. An id `GetGameObjectById` (0x005D5840) finds no
        // object for leaves the empty string (the JZ at 0x0066901F skips the assign); one it finds that is no
        // `CCObject` (the slot +0x18 cast null at 0x0066902C: the module, an area, the party) is "OBJECT_INVALID"
        // (0x00B082C0).
        let v = m.pop()?;
        let s = match v {
            Value::Int(i) => i.to_string(),
            Value::Float(f) => format!("{f:.6}").chars().take(30).collect(),
            Value::Object(o) => match self.game.world.get(o) {
                None => String::new(),
                Some(x) if x.kind.is_object() => x.tag.clone(),
                Some(_) => "OBJECT_INVALID".to_string(),
            },
            _ => "(can not cast variable to string)".to_string(),
        };
        m.push(Value::String(Arc::from(s)));
        Ok(())
    }

    // LogTrace 0x006688A0: the int, the entry and the target popped in that order, any failed pop failing the command
    // (0x00668905, 0x00668928, 0x00668953) with nothing logged. The popped int is never read: the entry goes on the
    // Script channel ([`SCRIPT_LOG_CHANNEL`], 0x006689B5), and the target is looked up (0x0066897C) but never appears.
    // The line is Paragon's script trace's own form, as its other commands' are: the exe's file line (its format
    // 0x00B03AB0, the source file and line 0x00B082F8 and 0x10E6) is `ECLog`'s to shape.
    pub(crate) fn log_trace(&mut self, m: &mut Machine) -> Result<(), String> {
        m.pop_int()?; // CALL 0x00A2F3C0 at 0x006688FA
        let entry = m.pop_string()?; // CALL 0x00A2F4C0 at 0x00668921
        m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066894C
        self.game.print(format!("[{SCRIPT_LOG_CHANNEL}] {entry}")); // CALL 0x004BFA20 at 0x006689C7
        Ok(())
    }

    // DEBUG_PrintToScreen 0x0064E290: three pops, nothing shown.
    pub(crate) fn debug_print_to_screen(&mut self, m: &mut Machine) -> Result<(), String> {
        // DEBUG_PrintToScreen: to the log.
        let text = m.pop_string()?;
        m.pop_int()?;
        m.pop_float()?;
        self.game.print(format!("screen: {text}"));
        Ok(())
    }

    // Warning 0x0064E450 (shared with SendToRunDatabase 174): pops the string, shows nothing.
    pub(crate) fn warning(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        self.game.print(format!("warning: {s}"));
        Ok(())
    }

    // IsStringEmpty 0x00657D80: handler (DAOLib dev/script_commands)
    pub(crate) fn is_string_empty(&self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.push(Value::Int(s.is_empty().into()));
        Ok(())
    }

    // GetArraySize 0x006608F0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_array_size(&self, m: &mut Machine) -> Result<(), String> {
        let size = match m.pop()? {
            Value::Array(_, elements) => elements.len() as i32,
            // A value that is not an array has size 0, pushed as the command's answer (0x006609AD).
            _ => 0,
        };
        m.push(Value::Int(size));
        Ok(())
    }

    // GetGameMode (0x0065E490, DAOLib dev/script_commands/game_modes.md): the mode as the
    // last switch set it, GM_EXPLORE at first; in GM_FLYCAM (6) the mode it was switched
    // from, so a script never sees FlyCam unless FlyCam followed FlyCam.
    pub(crate) fn get_game_mode(&self, m: &mut Machine) -> Result<(), String> {
        let mode = self.game.world.game_mode_controller().script_mode();
        m.push(Value::Int(mode as i32));
        Ok(())
    }

    // GetGameDifficulty (0x00654CB0, DAOLib dev/script_commands/actionsys.md): the client options' difficulty,
    // which the host puts here (gui_options.rs); GAME_DIFFICULTY_NORMAL, 1, without one.
    pub(crate) fn get_game_difficulty(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.interface().game_difficulty));
        Ok(())
    }

    // GetLowResTimer (0x0064E960) pushes `GetTickCount()`: real milliseconds, a 32-bit count pushed as an int (so it
    // wraps), which neither a pause nor the world's speed touches. Here the real clock the AI slice reads
    // ([`crate::ai::ai_slice::SliceState::now_us`]) in whole milliseconds, wrapped the same way. Scripts take the
    // difference of two readings. Left: the count's origin, Windows' start in the exe and the clock's first reading
    // here, so a first reading is small where the exe's is the machine's uptime.
    pub(crate) fn get_low_res_timer(&self, m: &mut Machine) -> Result<(), String> {
        let ms = self.game.world.slice().now_us().div_euclid(MICROSECONDS_PER_MS);
        m.push(Value::Int(ms as u32 as i32));
        Ok(())
    }
}
