//! Character creation and level-up mode entry and exit.

use crate::gui::tree::Tree;

/// Character creation's mode (`GameModeCharGen`): the level-up screen is the same mode with its data's flag (+0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharGenMode {
    /// The level-up screen, not creation (+0).
    pub level_up: bool,
    /// Whether the game was paused as the mode was entered (+1): its leave unpauses only if it was not.
    pub was_paused: bool,
    /// The mode's finished byte (+2, GameModeCharGen +0x86): `IsFinished` (0x00719250) answers it, `IsInterruptible`
    /// (0x00719260) its negation. The constructor (0x00719222) and the enter (0x0071956A) clear it; `SetFinished`
    /// (0x00719290, [`Self::finish`]) sets it, reached from the full screen's finish (`FinishFullScreenGUIForMode`
    /// 0x0060B200's JMP at 0x0060B241).
    pub finished: bool,
}

/// What the character-generation mode's enter asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharGenEnter {
    /// The one full-screen screen shown: 1 (creation's) or 0x2E (the level-up's).
    pub screen: i32,
    /// The input group's name the enter activates.
    pub input_group: &'static str,
    /// The animation manager unpaused (`AnimationManager` slot 0x14, `SetPaused(0)` 0x00810300; 0x0071966D): creation's
    /// alone, the level-up's screen (0x2E, 0x00719657) jumps past it. Paragon's pause is Bevy's virtual time (ledger:
    /// `replaced`), so the host that runs creation over a paused game keeps its animations running on this.
    pub unpause_animations: bool,
}

impl CharGenMode {
    /// The enter (0x00719540): the finished byte cleared before anything else (0x0071956A), the input group activated,
    /// whether the game was paused remembered (0x00719602) before its own `SetPaused(1)` (0x00719610), the selected
    /// character the controlled one (0x00719641), the one full-screen screen shown (`ShowOnlyFullScreen` 0x00611740,
    /// 0x00719652 or 0x0071965B), for creation the animation manager unpaused (0x0071966D), the camera's collision off
    /// (0x00719675). The world's part is the mode's enter in the switch ([`crate::game_modes::enter_leave`]), with
    /// `paused` the game's pause as the enter finds it; the host's is [`game_mode_char_gen_entered`].
    pub fn enter(&mut self, paused: bool) -> CharGenEnter {
        self.was_paused = paused;
        self.finished = false;
        self.entered()
    }

    /// What the enter asks of the host, by the level-up byte (+0x84): the screen, the input group, the animations'
    /// unpause.
    pub fn entered(&self) -> CharGenEnter {
        CharGenEnter {
            screen: if self.level_up { 0x2E } else { 1 },
            input_group: if self.level_up {
                "GameModeCharGen_LevelUp"
            } else {
                "GameModeCharGen"
            },
            unpause_animations: !self.level_up,
        }
    }

    /// `IsInterruptible` (0x00719260, slot 12): `CMP byte [ECX+0x86], AL` / `SETZ AL` at 0x00719262, true until the
    /// mode is finished.
    pub fn is_interruptible(&self) -> bool {
        !self.finished
    }

    /// `SetFinished` (0x00719290: `MOV byte ptr [ECX + 0x86], 1` / `RET`): the mode is over, `IsFinished` answers true
    /// and `IsInterruptible` false.
    pub fn finish(&mut self) {
        self.finished = true;
    }

    /// The leave (0x00719690): the screen 1 hidden and `GameMode::Leave`; the game unpaused when it is paused now and
    /// was not as the mode was entered. Answers whether to unpause. The level-up's input group is not taken here (the
    /// leave names `GameModeCharGen` only).
    pub fn leave(&self, paused_now: bool) -> bool {
        paused_now && !self.was_paused
    }
}

/// `GameModeCharGen::Enter` (0x00719540), the GUI tree's part, once the controller's switch has entered the mode (the
/// pause and the animations are the switch's, [`crate::game_modes::enter_leave`]): the screens' creature the controlled
/// one (`SetSelectedChar` 0x0060C830 at 0x00719641). The screen's show, the input group and the camera are the host's,
/// from the answer.
///
/// Not made: the JZ at 0x00719623 past the creature and the screen where the GUI system (the app's +0x158) is null,
/// which lives as long as the app and which `StartCharGen` (0x0066B0E0), the mode's one way in, has itself just asked
/// for scene 0x2E (0x0066B32B); the -1 at 0x00719634 for a null app, which 0x0071961B has just read through; and
/// `GetParty` (0x00719625), whose answer `GetControlledCreatureId` writes over at 0x00719639 before anything reads it.
pub fn game_mode_char_gen_entered(world: &crate::world::World, tree: &mut Tree) -> CharGenEnter {
    tree.set_selected_char(Some(crate::game::party::selection::controlled(world.party_state())));
    world.interface().chargen.entered()
}
