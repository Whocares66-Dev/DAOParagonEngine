//! `GameModeExplore::Enter`, the world's share.

use crate::gui::GameMode;
use crate::world::World;

impl World {
    /// `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs first, once the switch
    /// has made `mode` (explore or combat) the current one, the world's share: the party's members are auto
    /// levelled (`AutoLevelUpParty`, 0x0070E966) in explore only (the combat mode's +0x5C is 1, 0x0070E95E), and last,
    /// with a training under way (the tutorial control's +0x88, 0x0070EA35), the game is paused (`SetPaused(1, 0)`,
    /// 0x0070EA46). Between them the mode's count of the colour fade is zeroed (+0xC0, +0xC4, 0x0070E8DF): each of the
    /// two modes is its own object with its own count, which its own enter zeroes, so one count zeroed at either enter
    /// is the two.
    ///
    /// The rest of the enter is elsewhere: `GameMode::Enter` (0x0070E849) and `SetEnabled(1)` (0x0070E89C) are the
    /// switch's (`Self::switch_taken`, `Tutorials::mode_changed_by`); the input groups (0x0070E8C8, 0x0070E9B4,
    /// 0x0070EA6D) and the pre-move byte (0x0070E943) are the input's (`crate::input::explore`); the host's are the
    /// pending target (+0xBC, 0x0070E92F), the default character (0x0070E959, `Tree::select_default_character`), the
    /// glow of a key held (0x0070EA03) and the camera's retarget (0x0070E863, `RetargetCamera` 0x0070BDF0) but for its
    /// `FlagSteeringReset` (0x0070AB00), which is the world's
    /// ([`crate::game_modes::game_mode_controller::GameModeController::steering_reset`]). Its parts: the colour fade's
    /// count (`FrameEffects::explore_enter_colour_fade`, called here), the input's (`InputState::explore_enter`, from the
    /// switch's input layers), the GUI's default character and the key's glow (the host's, on the switch's message).
    ///
    /// Left: the stores to +0x90 and +0x94 (0x0070E857), which only the mode's copy constructor (0x0070C5A0) reads;
    /// `UpdateRoom` (0x0070E8F8) and `SetFocusObject` (0x0070E916), since the host works the controlled creature's room
    /// out every frame; `ClearCursorLookTarget` (0x0070E93E), which finds nothing remembered, the leave of explore or
    /// combat having cleared it (0x00711560) and no other mode setting it; the tests for no module and no tutorial
    /// control (0x0070E872, 0x0070E885, 0x0070EA22), which explore and combat always have.
    pub(super) fn game_mode_explore_enter(&mut self, mode: GameMode) {
        self.game_mode_controller_mut().steering_reset = true; // RetargetCamera 0x0070BDF0 -> 0x0070AB00
        if mode == GameMode::Explore {
            // `GameModeExplore::AutoLevelUpParty` (0x0070D760, CALL 0x0070E966) -> `GUICharGenBase::HandleMessage`
            // (0x007FCF60): delivers `CHARGEN_AUTOLEVEL` synchronously on the module for each active member set to
            // auto-level, re-testing each subsequent member after the prior delivery runs.
            let count = self.party_state().membership.active().len();
            let mut at = 0;
            while let Some((next, creature)) = crate::gui::explore_targeting::auto_level_up_next(self, at, count) {
                at = next;
                let module = self.module();
                if module == crate::scripting::value::OBJECT_INVALID {
                    continue;
                }
                let event = crate::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(
                    module, creature,
                );
                self.deliver_now(module, event, None);
            }
        }
        self.frame_effects_mut().explore_enter_colour_fade();
        // The `TrainingTutorialMode` group pushed with the pause (0x0070EA6D) is the input's (`crate::input::explore`).
        if self.interface().training_mode != 0 {
            self.set_paused(true, false);
        }
    }
}
