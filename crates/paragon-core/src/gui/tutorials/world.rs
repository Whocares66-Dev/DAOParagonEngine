//! World hooks for consuming tutorial pages and opening the escape menu.

use super::Consume;
use crate::world::World;

impl World {
    /// `TutorialControl::ConsumeTutorial` (the handler 0x00693630) in the game mode of now: the list consumed
    /// ([`TutorialControl::consume_in`](super::TutorialControl::consume_in)). If this empties a list that had paused
    /// the game in explore or combat, the game unpauses (`SetPaused(0, 0)` at 0x006936FA, [`World::set_paused`],
    /// with the usual refusal in training mode).
    pub fn consume_tutorial(&mut self, what: Consume) {
        let mode = self.game_mode_controller().mode();
        if self.interface_mut().tutorials.consume_in(what, mode) {
            self.set_paused(false, false);
        }
    }

    /// `GUI::GUIMainMenu::OnShow` (0x0072E130), the Escape menu's show, its part in the world: the module's tutorial
    /// control (+0x498) has `Tutorials.Enabled` turned off (`SetEnabled(0)`, 0x0072E169), whatever the game mode. With
    /// no module (`GetModule` 0x005D4FC0 null, the jump at 0x0072E140) the flag is left as it was. The control's own
    /// null test (0x0072E14D) is left: the control here is a value of the world's interface, always there. The host's:
    /// the HUD's hide (the menu's +0xB8, slot +0x74, 0x0072E179), done with or without a module, and the scene's own
    /// show (`GUIScene::OnShow`, 0x0072E17E).
    pub fn gui_main_menu_on_show(&mut self) {
        if self.get(self.module()).is_some() {
            self.interface_mut().tutorials.enabled = false;
        }
    }
}
