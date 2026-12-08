//! Start-menu credits and pregame mode entry.

use crate::gui::full_screen::Screen;
use crate::gui::mode_effects::{CreditEntry, handle_message_show_credits_message, return_to_start_menu_credits_name};
use crate::gui::tree::Tree;

/// The pregame data's scene for none (`CMP EAX, -0x1` at 0x0064CCCF; `ReturnToStartMenu` 0x005DD310 files it without
/// credits).
pub const NO_PREGAME_SCENE: i32 = -1;

/// The theme `GameModePregame::Enter` (0x0064CB50) sets: the string at 0x00B06C0C, `SetTheme` with false at 0x0064CC91.
pub(super) const PREGAME_THEME: &str = "music/_menu";

impl Tree {
    /// The start menu's Credits: `GameModePregame.RefreshCreditEntries` makes the list (0x0064D7A0, `entries` its
    /// making), `GameModePregame.ShowCredits <n>` shows entry n (0x0064D050). True where it was one.
    pub fn credit_message(&mut self, message: &str, entries: impl FnOnce() -> Vec<CreditEntry>) -> bool {
        if message == "GameModePregame.RefreshCreditEntries" {
            self.credit_entries = entries();
            return true;
        }
        let Some(args) = message.strip_prefix("GameModePregame.ShowCredits") else {
            return false;
        };
        let n: i32 = args.trim().parse().unwrap_or(0);
        // The entries' list (RefreshCreditEntries 0x0064D7A0, made by the movie's message before it); an `n` outside it
        // does nothing (0x0064D09F, the name copied into the scene at 0x0064D0A2). The scene lookup (screen 0x3E, slot
        // 0x60, `JZ` at 0x0064D06C) always finds the credits screen here, so that skip never occurs.
        let Some((name, chargen)) = handle_message_show_credits_message(&self.credit_entries, n) else {
            return true;
        };
        self.credits_chargen = chargen; // the music object's +0x95 = (n != 0)
        name.clone_into(&mut self.credits_name);
        if !self.up(Screen::Credits) {
            self.full_screens.show_and_push(Screen::Credits);
        }
        true
    }

    /// `GameModePregame::Enter` (0x0064CB50) on the tree, the start menu shown: the scene the pregame data holds
    /// (+0x84) is pushed when it is not -1 (`CMP -1` at 0x0064CCCF, `ShowAndPushScene` 0x00610CE0 at 0x0064CCD7), and
    /// taken, so the menu shown again pushes nothing. The data's scene is the credits' (62) or -1 and no other:
    /// `ReturnToStartMenu` (0x005DD310, [`crate::world::World::return_to_start_menu`]) and a failed load
    /// ([`crate::world::World::fail_load`]) are all that make the data, and a tree no enter was filed on holds 0, which
    /// is none too. The credits are shown with the file `ReturnToStartMenu` names (0x005DD403 to 0x005DD4CF,
    /// [`return_to_start_menu_credits_name`] over the module's name it kept, `pregame_credits_module`, the options'
    /// `language` and the resource manager's `has_resource`): the base game's `dao` unless the module has its own.
    /// Answers the theme the enter sets, [`PREGAME_THEME`] (`SetTheme` 0x005BB510 with false at 0x0064CC91), for the
    /// host's music.
    ///
    /// The rest of the enter is where its state is: the base enter, the box of the data (+0x88, `ShowPopup` at
    /// 0x0064CCC4) and the cleared requests in `World::switch_taken`; the input group in
    /// [`crate::input::contexts::mode_group`]; `ResetForPregame` (0x006D0720 at 0x0064CC20) in
    /// [`crate::gui::views::SaveView::reset_for_pregame`]; `[Movies] FirstRun` cleared and saved (0x0064CCE2) in the
    /// options' `end_first_run`; the start menu's scene shown (the GUI system's slot 0x78, `ShowStartMenu` 0x00610820,
    /// at 0x0064CC0F) is the tree's `front_end` 0.
    ///
    /// Left: the module's unload (`UnloadModule` 0x005D6A50 at 0x0064CB9F), the host's start over, which makes the
    /// script world again from the install's files; `ShowStartMenuContents` cleared (the bool at +0x8C, slot 0x54 with
    /// 0 at 0x0064CB88), which `GameModePregame::Update` (0x0064CD20) sets again once the core rim files are loaded:
    /// nothing loads under Paragon's menu, so the tree answers it 1 at once; the movie player stopped (`g_graphics`
    /// slot 0xC0, its slot 0x18 at 0x0064CC3C): `GameModeMovie::Finish` (0x006DC040) stops it before the menu's mode is
    /// asked for, and the host's menu waits on `movie_playing`; and the player's slot 0x30 with 1 (0x0064CC57; 0 at the
    /// leave, 0x0064CFAD), a flag of the exe's movie player that Paragon's video has not.
    pub fn game_mode_pregame_enter(&mut self, language: &str, has_resource: impl Fn(&str) -> bool) -> &'static str {
        let credits = Screen::Credits.id();
        let module = self.pregame_credits_module.take();
        if std::mem::replace(&mut self.pregame_scene, NO_PREGAME_SCENE) == credits {
            // The scene's +0xF8 name, written by `ReturnToStartMenu` (0x005DD4CF).
            self.credits_name = return_to_start_menu_credits_name(module.as_deref(), language, has_resource);
            self.full_screens.show_and_push(Screen::Credits); // CALL 0x00610CE0 at 0x0064CCD7
        }
        PREGAME_THEME
    }
}
