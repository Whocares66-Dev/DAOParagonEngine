use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_bool;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn set_game_mode(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGameMode(nGameMode) (0x0065E4E0, then GameModeController::SetGameMode 0x006414A0, the CALL at 0x0065E511,
        // with force 0 and no data). A number script.ldf does not name (outside -1 to 12) indexes the controller's mode
        // table at +0x58 unbounded (0x006414D8): undefined in the exe, and no script asks for one (every call names a
        // GM_* constant), so it is dropped here.
        // The request is filed only: the controller takes it at its next update (`World::tick`), so GetGameMode in the
        // same run still answers the old mode, and requests made in one frame collapse to the last (0x006414A0).
        let mode = m.pop_int()?;
        match GameMode::try_from(mode) {
            Ok(mode) => self.game.world.set_game_mode(mode, false), // CALL 0x0065E511
            Err(mode) => self.game.print(format!("SetGameMode: no game mode {mode}, dropped")),
        }
        Ok(())
    }

    pub(crate) fn show_start_menu(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ShowStartMenu (0x0066A5A0, DAOLib dev/script_commands/game_modes.md): the game
        // unpaused (0x005DD310, SetPaused(false, false)), then SetGameMode(8) asked for, unforced; entering
        // GameModePregame (0x0064CB50) tears the module down first (0x005D6A50). The music object's byte +0x94
        // (0x0066A61D) is set to bShowCredits: "end-of-game credits", which the credits' start (0x005BBA20) plays
        // `music/_EndOfGameCredits` for (`end_credits_music`). The pregame data's scene (+4) is 62, the credits, with
        // bShowCredits, else -1 (`PregameData::scene`). A pending module (g_eclipseGame+0xF0) would be loaded in
        // PREGAME's place, but only `-autologin` or command.ini writes it (0x00404B10), so a normal game always
        // takes the PREGAME path (game_modes.md "Byte and pending module"); the telemetry is not sent. The
        // credits' scene and the main menu are the host's.
        // SHOWSTARTMENU 0x0066A5A0: bShowCredits is popped for 1 or more arguments alone (`CMP argc,0 / JLE` at
        // 0x0066A5DC), else it stays 0 (0x0066A5D4); a cell that is no int fails the command with -639 (0x0066A5F2).
        let credits = opt_bool(m, args, crate::scripting::commands::SHOW_START_MENU_CREDITS_ARGS, false)?;
        self.game.world.interface_mut().end_credits_music = credits; // 0x0066A61D
        // `ReturnToStartMenu(credits)`, the CALL at 0x0066A633: unpaused through SetPaused, the pregame scene, and
        // GM_PREGAME filed, not switched (the controller's update takes it).
        self.game.world.return_to_start_menu(credits); // CALL 0x0066A633
        self.game.print(
            if credits {
                "gui: start menu, credits first"
            } else {
                "gui: start menu"
            }
            .to_owned(),
        );
        Ok(())
    }
}
