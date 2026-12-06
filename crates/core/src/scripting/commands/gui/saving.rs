//! The saving script commands' handlers (DoAutoSave, SaveGamePostCampaign), each a slot of the exe's
//! `CVirtualMachineCommands` table.

use crate::gui::may_autosave;
use crate::scripting::commands::Functions;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    // SaveGamePostCampaign (COMMAND_SAVEGAMEPOSTCAMPAIGN 832: `00677f76 PUSH 0x660be0 / PUSH 0x340` in
    // InitializeCommands 0x00675210), 0x00660BE0: pops nothing; builds a SaveGameMessage (slot -1, kind 3, empty name)
    // and sends it through `ClientExoApp+0x150` (Messages::Send 0x004D20C0) to the save proxy, whose handler
    // (SaveLoadProxy::HandleMessage_SaveGameMessage 0x006D1C60) begins the save with `CClientExoApp::BeginSave`.
    // Kind 3 passes the controller's gate (`save::ask::ask_for_save`); the host carries it out.
    pub(crate) fn save_game_post_campaign(&mut self) -> Result<(), String> {
        self.game.world.interface_mut().post_campaign_save_asked = true;
        Ok(())
    }

    pub(crate) fn do_auto_save(&mut self) -> Result<(), String> {
        // DoAutoSave (0x00660B20, DAOLib dev/script_commands/players.md): nothing popped, 0 returned; with the options'
        // AutoSave on a SaveGameMessage (slot -1, kind 1: autosave, empty name) goes straight to the save proxy
        // (Messages::Send), which asks the mode controller at once (0x006CB740, `may_autosave`: refused only around
        // loading) and writes later. The setting is the host's; it takes the request (`take_autosave`), tests it and
        // picks the slot (players.md "The slot and the gates").
        if may_autosave(self.game.world) {
            self.game.world.interface_mut().autosave_asked = true;
        }
        Ok(())
    }
}
