use crate::gui::GameMode;
use crate::gui::script_commands::{set_death_hint, set_load_hint};
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn set_load_hint(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660F17
        // SETLOADHINT 0x00660EE0 (COMMAND_SETLOADHINT 322): the 2DA reference is popped for 2 or more arguments alone
        // (`CMP argc,2 / JL` at 0x00660F38), else it stays 206 (0xCE, set at 0x00660F3D).
        // CALL 0x00A2F3C0 at 0x00660F52 (206 for a shorter call)
        let table = opt_int(m, args, 2, 206)?;
        // Looked up at the call: a table or row not found returns before ForScript_SetLoadHint (0x00660F8A,
        // 0x00660FA6), the earlier hint kept.
        if let Some(strref) = set_load_hint(self.game.tables(), table, hint) {
            self.game.world.interface_mut().load_hint = Some(strref);
        }
        Ok(())
    }

    pub(crate) fn set_death_hint(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660DF7
        // SETDEATHHINT 0x00660DC0 (COMMAND_SETDEATHHINT 321: `00676ff5 PUSH 0x660dc0 / PUSH 0x141`): the 2DA reference
        // is popped for 2 or more arguments alone (`00660e25`), else it stays 205 (0xCD).
        // CALL 0x00A2F3C0 at 0x00660E32 (205 for a shorter call)
        let table = opt_int(m, args, 2, 205)?;
        if let Some(strref) = set_death_hint(self.game.tables(), table, hint) {
            self.game.world.interface_mut().death_hint = Some(strref);
        }
        Ok(())
    }

    pub(crate) fn show_death_screen(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowDeathScreen(bCaptured) (0x00660D60, DAOLib dev/script_commands/spells_combat.md): CapturedOnDeath is
        // 1 alone, then the game mode dead (2) always; the screen is the host's (GameModeDead shows GUIDeath).
        let captured = m.pop_int()? == 1;
        self.game.world.interface_mut().captured_on_death = captured;
        // Filed (SHOWDEATHSCREEN's `SetGameMode(2, 0)`, the CALL at 0x00660DB1).
        self.game.world.set_game_mode(GameMode::Dead, false); // CALL 0x00660DB1
        self.game
            .print(format!("gui: death screen{}", if captured { ", captured" } else { "" }));
        Ok(())
    }
}
